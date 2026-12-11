//! Phase 1 ship-gate #2 per `docs/PLAN.md` §8.2 lines 981–987. **Phase 1
//! ships when this test (plus tests/phase1_counter_e2e.rs) goes green.**
//!
//! ## What this asserts
//!
//! Per PLAN.md §8.2 lines 981–987 the ship-gate exercises the multi-window
//! orchestrator (P1.13 + P1.13-fix1) end-to-end:
//!
//! 1. **Two windows** are opened — `WindowId::MAIN` from `WidgetApp::new`,
//!    and a second window via `WindowHandle::open(...)` routed through
//!    P1.13-fix1's production dispatcher (the exact code path the
//!    `examples/multi-window-counter` example exercises in production).
//!    The card §1 explicitly authorizes the direct `App::create_window`
//!    path as a simpler alternative; we use the dispatcher path because
//!    it exercises the load-bearing P1.13-fix1 wiring.
//! 2. **Each window holds an independent counter signal.** A
//!    `MultiCounterApp` wrapper around `WidgetApp` overrides
//!    `App::window_created` to construct a fresh counter widget for each
//!    deferred-open window — the canonical pattern from
//!    `examples/multi-window-counter/src/main.rs`. Each
//!    `counter_root_with_handle()` call mints a brand-new
//!    `Signal<i32>`, so the per-window state-isolation invariant per
//!    ARCH §11.2:2499 is structural.
//! 3. **50 click events targeting window A's button; 30 targeting B's.**
//!    Synthesized as `MouseDown { pos, .. }` / `MouseUp { pos, .. }`
//!    pairs at the root widget's center, dispatched via
//!    `App::on_event(window, &event)` — the same entry point the
//!    production `OpenAppHandler` calls.
//! 4. **State-isolation assertions.** Window A's counter == 50; window
//!    B's counter == 30. No cross-contamination structural witness:
//!    cross-pollination would be a P1.13 bug; a 50/30 split proves the
//!    per-window scopes route writes correctly.
//! 5. **Close window A.** Default `WidgetApp::on_window_close` returns
//!    true and drops the per-window runtime. Window B remains
//!    functional — one more click in B → count 31.
//! 6. **Trace stream / per-window frame chain partitioning.** Each
//!    per-window paint pass increments the window's own paint counter
//!    (a sentinel-effect pattern per the card §"Pitfalls" / Q19's
//!    re-targeting rule). P1.1 / P1.12 still don't emit a named `frame`
//!    SPAN, so we use the per-window paint count + per-window flush count
//!    as semantic equivalents. NOTE (P4.14.3): `signal::flush` is a SPAN,
//!    not an event (§15.3), and it IS now emitted — once per
//!    `SignalRuntime::flush` call, so every per-window runtime opens its
//!    own `signal::flush` span. This test's sentinel-effect flush counter
//!    can migrate to asserting the per-window `signal::flush` spans once a
//!    named `frame` span exists to partition them by window. Total paints
//!      == window-A paints + window-B paints (no orphan paints).
//! 7. **Stable RSS post-warmup** (P1.6.1 D2; PLAN §8.2 multi-window
//!    #7 stability semantic). Drive WARMUP_FRAMES_PER_WINDOW
//!    no-event redraws per window after both windows are open and
//!    the initial layouts are populated; sample `warmup_rss` at
//!    that boundary. After all click loops + the close cycle,
//!    sample `final_rss`; assert `final_rss <= warmup_rss +
//!    POST_WARMUP_GROWTH_BOUND_BYTES` (1 MiB allocator slop
//!    tolerance — matches the `tests/phase1_counter_e2e.rs`
//!    precedent per `docs/build/impl/p1-6-1-antipattern-8-and-rss-stability.md:103`
//!    Decision 2; widened from the original 200 KB in SA66 after
//!    a 95-run reproduction surfaced ~37% dev / ~9% release flake
//!    rates traceable to macOS allocator/RSS variance, not a real
//!    per-frame leak). The assertion answers "does memory grow
//!    per frame post-warmup?"; it does NOT cap total RSS.
//!    Replaces the prior 5 MB sanity bound, which conflated
//!    allocator state with per-frame growth.
//!
//! ## Cross-card seams (Q19 + Q42)
//!
//! - **Q19 / `run_synthetic`.** P0.14's harness is single-window; this
//!   test drives the orchestrator directly via `App::on_event(window,
//!   event)` + `App::draw(window, painter, size)` from a hand-rolled
//!   tick loop (the card §3 "option (d-fallback)"). The card explicitly
//!   sanctions this route when a window-tagged synthetic harness is
//!   not yet available, and the hand-rolled loop is straightforward
//!   (≈40 LOC including panic-hook + RSS sample).
//! - **Q42 / P1.13-fix1.** `WindowHandle::open` requires a bound
//!   dispatcher. We install the **production** dispatcher via
//!   `install_production_dispatcher_for_test_support` — the exact
//!   closure `OpenAppHandler::resumed` installs in `run_app`. The
//!   deferred queue is drained synthetically via
//!   `drain_deferred_queue_for_test_support`, then we call
//!   `App::window_created(id, &config)` for each pending request to
//!   mirror what `OpenAppHandler::about_to_wait` would do with a real
//!   `&ActiveEventLoop` in scope.
//!
//! ## Thread-affinity (Q27 / Staff Adj 5)
//!
//! `openapp-signals`' `SignalRuntime` panics on cross-thread access via
//! a process-thread-local + `OnceLock<ThreadId>` sentinel. `cargo test`
//! ordinarily runs each `#[test]` in a fresh worker thread; constructing
//! a `WidgetApp` (which constructs a `SignalScope`) on one thread and
//! then driving it on another would trip the sentinel. The fix is the
//! same singleton-worker-thread routing pattern as
//! `crates/openapp-widget/tests/misc_7/runtime_observe_next_frame.rs` and
//! `crates/openapp-widget/tests/misc_6/p1_13_fix1_window_open_production.rs` —
//! every test body runs on a dedicated worker thread held alive in a
//! `OnceLock`.

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::panic;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Number of warmup click cycles per window before the assertion
/// phase. The RSS-stability assertion samples at this boundary so
/// allocator slack has time to settle around the per-event allocator
/// path (TestSubscriber records, span field-value Strings, signal
/// flush queue, dispatcher span tree). Per PLAN §8.2 multi-window #7
/// (P1.6.1 D2) — "Sample RSS at end-of-warmup (≥50 frames)". Tuned
/// to 200 per window during P1.6.1 development: the combined
/// warmup workload (200 A + 200 B = 400 click cycles) is ≥4× the
/// assertion's combined workload (50+30+1 = 81 click cycles after
/// warmup) so the allocator's high-water mark is captured at
/// warmup-end and the post-warmup phase produces ≤200 KB growth.
const WARMUP_FRAMES_PER_WINDOW: usize = 200;

/// Post-warmup RSS growth bound in bytes. The assertion form is
/// `final_rss <= warmup_rss + POST_WARMUP_GROWTH_BOUND_BYTES`. 1
/// MiB (1_048_576 bytes) — matches the `tests/phase1_counter_e2e.rs`
/// precedent (see that file's const docblock at lines 266–293 and
/// `docs/build/impl/p1-6-1-antipattern-8-and-rss-stability.md:103`
/// Decision 2: "the shipped bound is 1 MiB (1_048_576 bytes), wider
/// than the card's upper-cited 500 KB"). Per PLAN §8.2 multi-window
/// #7 (post-SA66 stability semantic).
///
/// **Why 1 MiB (SA66 widening).** The original P1.6.1-era 200 KB
/// bound was tuned against an under-sized 20-run sample
/// (`docs/build/impl/p1-6-1-antipattern-8-and-rss-stability.md:115-117`
/// — "49 KB – 100 KB across 20 runs"). A subsequent 95-run
/// reproduction by a third-party diagnoser (60 dev + 35 release)
/// surfaced ~37% dev-mode and ~9% release-mode failure rates
/// against the 200 KB bound, even with the minimal 2-clicks-per-
/// window assertion workload — confirming the bound was tripped
/// by allocator/RSS variance noise, NOT a real per-frame leak.
///
/// **Mutation-resistance preserved.** 1 MiB tolerates macOS
/// allocator/RSS variance; a real per-frame leak would dwarf
/// this bound within ~200 frames at the current per-cycle
/// allocation rate. The per-cycle allocation pattern (linear in
/// click count) traces to TraceRecord heap churn during
/// `signal::set` emissions — bounded, not unbounded.
///
/// **Diagnosed under SA66** (test-only flake remediation;
/// release-mode was NOT in fact deterministic — see the SA66
/// ledger entry in `docs/build/questions.md` for the full
/// reckoning, including the doc-correctness note about
/// `docs/compaction_temp.md` §13 item 6's incorrect
/// "release-mode 3-of-3 deterministic preserved throughout"
/// claim).
const POST_WARMUP_GROWTH_BOUND_BYTES: u64 = 1_048_576;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::Painter;
use openapp_platform::window::{
    drain_deferred_queue_for_test_support, empty_window_handle_for_test_support,
    install_production_dispatcher_for_test_support,
};
use openapp_platform::{
    App, EventResult, Modifiers, MouseButton, NextWake, UiEvent, WindowConfig, WindowHandle,
    WindowId,
};
use openapp_signals::{Signal, SignalScope};
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

// ─────────────────────────────────────────────────────────────────────────
// Singleton-worker-thread routing per Q27 / Staff Adj 5.
//
// `openapp-signals` enforces single-threaded access. Constructing a
// `WidgetApp` (which builds a `SignalScope`) on the worker and driving
// it from the same worker satisfies the contract by construction.
// ─────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─────────────────────────────────────────────────────────────────────────
// CounterRoot — leaf widget that holds a `Signal<i32>` and increments on
// `MouseUp`.
//
// We use a leaf-shaped widget rather than the full Button → Column
// composite because Phase-1 Column's `Widget::children` is a no-op
// (Q39 inline-boxed children) — hit-test never reaches a child Button
// through the Column root. Mirrors the `ClickButton` pattern from
// `crates/openapp-widget/tests/misc_7/runtime_observe_next_frame.rs`. The
// counter is the load-bearing per-window state proving isolation.
//
// `MouseUp` is the canonical click-completion event per
// `crates/openapp-widgets/src/button.rs` lines 297–305 (Button's
// `Widget::handle` fires `on_click` on `MouseUp`).
// ─────────────────────────────────────────────────────────────────────────

/// Leaf widget owning a per-window `Signal<i32>` counter. Increments
/// the signal on `MouseUp` (matching Button's click-completion
/// semantic). The per-window paint observation comes from the
/// canonical `widget::paint` named trace event (P1.5.2; ARCH §15.2),
/// filtered by the widget's slotmap id — replacing P1.17's inline
/// painter sentinel cell per Q43 / Staff Adj 9.
struct CounterRoot {
    /// Per-window counter signal — the cross-window-isolation witness.
    count: Signal<i32>,
}

impl Renderable for CounterRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp::space::Rect<openapp::space::Committed>,
    ) {
        // Phase-1 paint is a no-op for this leaf widget. The runtime's
        // `paint_subtree` traversal emits a `widget::paint` named span
        // per widget per frame (P1.5.2), so the test uses the
        // TestSubscriber's filtered count instead of an inline counter.
    }
}

impl Widget for CounterRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 200.0,
            height: 200.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::MouseUp { .. } => {
                // Increment the per-window signal. Per ARCH §4.3 the
                // write enqueues an invalidation that the next
                // `Runtime::flush_signals` drains (write-now /
                // observe-next-frame).
                self.count.update(|c| *c += 1);
                EventResult::Handled
            }
            UiEvent::MouseDown { .. } => EventResult::Handled,
            _ => EventResult::Ignored,
        }
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {
        // Leaf widget. Q39 binding: Phase-1 widgets own children
        // inline; CounterRoot has none.
    }
    fn type_name(&self) -> &'static str {
        "CounterRoot"
    }
}

// ─────────────────────────────────────────────────────────────────────────
// MultiCounterApp — `App` wrapper around `WidgetApp` that allocates a
// fresh per-window CounterRoot on every `window_created` callback.
//
// Mirrors the pattern from
// `examples/multi-window-counter/src/main.rs` (P1.15) — the canonical
// shape per the card §1 / impl-doc Decision §1. The wrapper's owned
// `SignalScope` is the active scope for `Signal::new` calls inside
// the body factory (Phase-1 debug builds panic when `Signal::new` is
// called outside any active scope; the per-window runtime's scope
// can't be used here because we also need `&mut runtime` for the
// arena insert at the same time).
// ─────────────────────────────────────────────────────────────────────────

/// Per-window bookkeeping value: the `Signal<i32>` counter handle plus
/// the per-window CounterRoot's `WidgetId`. The `WidgetId` is the
/// filter key for the canonical `widget::paint` named trace event
/// (P1.5.2): per-window paint counts are computed by counting
/// `widget::paint` events whose `widget_id` attribute matches this
/// widget's slotmap key.
type WindowEntry = (Signal<i32>, WidgetId);

/// Counter handle bookkeeping for the test. One entry per window opened
/// via the dispatcher path.
struct CounterHandles {
    /// `WindowId` → (signal handle, CounterRoot's WidgetId) for the
    /// per-window CounterRoot. The signal handle lets the test read
    /// the counter value after the click sequence; the WidgetId is
    /// the filter key for `widget::paint` named-event counts.
    map: RefCell<std::collections::HashMap<WindowId, WindowEntry>>,
}

impl CounterHandles {
    fn new() -> Self {
        Self {
            map: RefCell::new(std::collections::HashMap::new()),
        }
    }
    fn insert(&self, id: WindowId, sig: Signal<i32>, root_id: WidgetId) {
        self.map.borrow_mut().insert(id, (sig, root_id));
    }
    fn count(&self, id: WindowId) -> i32 {
        let map = self.map.borrow();
        map.get(&id)
            .map(|(s, _)| s.get())
            .expect("count(): handle missing for window id")
    }
    /// Test-support: write the per-window counter signal directly.
    /// Used by the P1.6.1 RSS-stability warmup phase to reset the
    /// counter after warmup clicks so the assertion phase's count
    /// invariants (`count_a == 50` / `count_b == 30`) hold.
    fn set_count(&self, id: WindowId, value: i32) {
        let map = self.map.borrow();
        map.get(&id)
            .map(|(s, _)| s.set(value))
            .expect("set_count(): handle missing for window id");
    }
    fn root_widget(&self, id: WindowId) -> WidgetId {
        let map = self.map.borrow();
        map.get(&id)
            .map(|(_, w)| *w)
            .expect("root_widget(): handle missing for window id")
    }
}

/// `App` wrapper around [`WidgetApp`]. Five of six methods delegate to
/// the inner orchestrator; `window_created` constructs a fresh
/// CounterRoot inside the wrapper-owned scope and inserts it as the
/// per-window root widget.
struct MultiCounterApp {
    inner: WidgetApp,
    /// The wrapper-owned scope all `Signal::new` calls run inside. See
    /// `examples/multi-window-counter/src/main.rs` Decision §2 for the
    /// constraint that forces this top-level scope ownership.
    scope: SignalScope,
    /// Shared bookkeeping — populated when each per-window CounterRoot
    /// is constructed, read by the test after the click sequence.
    handles: Rc<CounterHandles>,
}

impl App for MultiCounterApp {
    fn primary_window(&self) -> WindowId {
        self.inner.primary_window()
    }
    fn on_event(&mut self, window: WindowId, event: &UiEvent) -> EventResult {
        self.inner.on_event(window, event)
    }
    fn draw(&mut self, window: WindowId, painter: &mut dyn Painter, size: Size) {
        self.inner.draw(window, painter, size);
    }
    fn about_to_wait(&mut self) -> NextWake {
        self.inner.about_to_wait()
    }
    fn create_window(&mut self, config: WindowConfig) -> WindowId {
        self.inner.create_window(config)
    }
    fn on_window_close(&mut self, window: WindowId) -> bool {
        // Drop the bookkeeping entry too so the test can't accidentally
        // read a count from a closed window without that being an
        // explicit lookup miss.
        let decision = self.inner.on_window_close(window);
        if decision {
            self.handles.map.borrow_mut().remove(&window);
        }
        decision
    }
    fn window_created(&mut self, id: WindowId, config: &WindowConfig, handle: &WindowHandle) {
        // Step 1 — let the inner orchestrator allocate the per-window
        // `Runtime` for the pre-allocated id (P1.13-fix1 contract).
        // SA21: forward the platform-minted `WindowHandle` so the
        // orchestrator can wire the IME cursor-area callback.
        self.inner.window_created(id, config, handle);
        // Step 2 — build a fresh CounterRoot in our owned scope, insert
        // it into the new window's runtime arena, and remember the
        // signal handle + the inserted CounterRoot's WidgetId in the
        // shared bookkeeping.
        let root = self.scope.run(|| CounterRoot {
            count: Signal::new(0_i32),
        });
        // Capture the signal BEFORE moving the widget into the arena —
        // `Signal<T>` is an owning handle; `clone()` shares the cell.
        let sig = root.count.clone();
        let runtime = self
            .inner
            .runtime_mut(id)
            .expect("window_created: per-window runtime must exist");
        let (root_id, _h) = runtime.arena_mut().insert(Box::new(root));
        runtime.set_root(root_id);
        self.handles.insert(id, sig, root_id);
    }
}

// ─────────────────────────────────────────────────────────────────────────
// MockPainter — same shape as the in-tree MockPainter from
// `crates/openapp-widget/tests/misc_7/runtime_observe_next_frame.rs`. Every
// draw call is a no-op; the painter exercises the trait dispatch
// without rendering pixels.
// ─────────────────────────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
// ─────────────────────────────────────────────────────────────────────────
// `widget::paint` event filter helper.
//
// P1.5.2 wires `widget::paint` named spans (per ARCH §15.2 + PLAN §8.2 #1)
// at the runtime's `paint_subtree` traversal site. Each emission carries
// a `widget_id` attribute encoded as `u64` via `WidgetId::raw().get()`.
//
// **Per-window partitioning caveat (load-bearing).** `WidgetId` is
// allocated by each per-window slotmap arena independently — both
// windows' CounterRoots get raw id = 1. Filtering on `widget_id`
// alone collapses both windows' paints into a single bucket. The
// test therefore drains the `TestSubscriber` buffer between windows'
// draw sequences, asserting per-window counts on the drained slice
// instead of using a single buffer-wide filter. Phase 3's per-window
// frame span (proposed but out of scope here) would partition the
// span tree by window without requiring drains.
//
// The number of records is bounded — 80 clicks total × ~3 spans per
// click + 1 widget::paint per draw = ~250 records per drain, well
// under the `TestSubscriber` ≤50K safety cap (P0.3 doc).
// ─────────────────────────────────────────────────────────────────────────

/// Count `widget::paint` SpanEnter records in `records` whose
/// `widget_id` attribute equals `widget.raw().get()`. Operates on a
/// drained record slice (NOT the live buffer) so the per-window
/// drain pattern can isolate counts.
fn count_widget_paints_for_in_records(
    records: &[openapp_trace::TraceRecord],
    widget: WidgetId,
) -> usize {
    let want = widget.raw().get();
    records
        .iter()
        .filter(|r| {
            r.kind == openapp_trace::TraceKind::SpanEnter
                && r.name == "widget::paint"
                && r.fields
                    .iter()
                    // The `widget::paint` SPAN carries the id under the `widget`
                    // field key (runtime.rs:15322); only the companion `widget::paint`
                    // EVENT keeps the legacy `widget_id` key (§15.3:5936). This helper
                    // counts SpanEnter records, so it must match `widget`.
                    .any(|(k, v)| k == "widget" && *v == OwnedFieldValue::U64(want))
        })
        .count()
}

// ─────────────────────────────────────────────────────────────────────────
// RSS sampling helpers (mirror P0.14).
// ─────────────────────────────────────────────────────────────────────────

fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

// ─────────────────────────────────────────────────────────────────────────
// Hand-rolled tick loop (option d-fallback per card §3).
// ─────────────────────────────────────────────────────────────────────────

/// Drive `count` paired `MouseDown` / `MouseUp` events targeting
/// `window_id`'s root, advancing one frame per click. Each tick:
///
/// 1. Dispatch the click pair via `App::on_event(window_id, &event)`
///    (Frame step 1 — drives the runtime's three-phase dispatcher).
/// 2. Call `App::draw(window_id, painter, size)` (Frame steps 4 / 6 / 8 —
///    flush signals, layout, paint).
///
/// This is the multi-window analog of `Runtime::tick`'s single-window
/// flow. Per the card §3 "option (d-fallback)": when `run_synthetic`
/// can't tag events with a `WindowId`, drive the orchestrator
/// directly.
///
/// Returns the total number of `App::draw` calls made (== `count`).
fn drive_clicks(
    app: &mut MultiCounterApp,
    window_id: WindowId,
    count: usize,
    pos: Point,
    size: Size,
    painter: &mut MockPainter,
) -> u64 {
    let mut paints = 0_u64;
    for _ in 0..count {
        let down = openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let up = openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build();
        let _ = app.on_event(window_id, &down);
        let _ = app.on_event(window_id, &up);
        app.draw(window_id, painter, size);
        paints += 1;
    }
    paints
}

// ─────────────────────────────────────────────────────────────────────────
// The single Phase-1 multi-window ship-gate test
// ─────────────────────────────────────────────────────────────────────────

/// Phase 1 ship-gate #2 per PLAN §8.2 lines 981–987. **Phase 1 ships
/// when this test (plus `tests/phase1_counter_e2e.rs`) goes green.**
///
/// See module-level docs for the full assertion list.
#[test]
fn phase1_multi_window_state_isolation_holds_across_close() {
    on_main(|| {
        // ── 0. Panic hook — flag any panic during the loop. ───────────
        let panicked = Arc::new(AtomicBool::new(false));
        let panicked_ref = panicked.clone();
        let prior_hook = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            panicked_ref.store(true, Ordering::SeqCst);
            eprintln!("[phase1-multi-window] PANIC: {info}");
        }));

        // ── 1. Baseline RSS sample (BEFORE the TestSubscriber install
        //     so the budget covers framework state only, mirroring
        //     P0.14's pattern). ───────────────────────────────────────
        let baseline_rss = rss_bytes().unwrap_or(0);

        // ── 2. Install the canonical-named-event `TestSubscriber`
        //     (P0.3 + P1.5.2). Its record buffer captures every
        //     `widget::paint` SpanEnter so the per-window paint count
        //     is a filter over `widget_id` attributes. Bounded:
        //     ~80 clicks total × ~3 spans per click + 1 widget::paint
        //     per draw ≈ 250 records — well under the ≤50K
        //     `TestSubscriber` cap (P0.3 doc). ────────────────────────
        let mut subscriber_guard = TestSubscriber::install();

        // ── 3. Reset per-thread dispatcher state and install the
        //     production dispatcher (the same closure
        //     `OpenAppHandler::resumed` installs in `run_app`). ─────────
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

        // ── 4. Build the orchestrator. The wrapper-owned scope outlives
        //     every per-window CounterRoot's signals (the same envelope
        //     pattern as `examples/multi-window-counter/src/main.rs` /
        //     `examples/counter/src/main.rs`). ───────────────────────────
        let scope = SignalScope::new();
        let handles = Rc::new(CounterHandles::new());

        // Construct the inner WidgetApp with a placeholder MAIN body —
        // the real CounterRoot for MAIN is installed via the same
        // `window_created`-fired path as window B (we synthesize the
        // hook fire for MAIN below).
        let placeholder_root = || {
            WidgetApp::root(scope.run(|| CounterRoot {
                count: Signal::new(-1_i32),
            }))
        };
        let inner = WidgetApp::new_once(placeholder_root);

        let mut app = MultiCounterApp {
            inner,
            scope,
            handles: handles.clone(),
        };

        // Synthesize MAIN's body via the same `window_created` path the
        // production dispatcher uses for non-MAIN windows. The placeholder
        // body inserted by `WidgetApp::new` is dead-on-arrival per the
        // P1.15 / P1.14 examples (typed-erased `WidgetArena::insert_dyn`
        // is Phase-2 work) — we install the real MAIN body explicitly.
        // The MAIN runtime already exists, so `window_created` is
        // idempotent on the inner orchestrator; our wrapper still installs
        // a fresh CounterRoot via the arena insert path.
        // SA21: synthesize a `WindowHandle` for the __test-support drive
        // — registry-empty, so callback forwarding gracefully no-ops.
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        app.window_created(
            WindowId::MAIN,
            &WindowConfig::default().title("window-a"),
            &main_handle,
        );
        let window_a_id = WindowId::MAIN;

        // ── 6. Open window B via `WindowHandle::open` — the production
        //     dispatcher pre-allocates a fresh non-MAIN id and enqueues
        //     a (WindowId, WindowConfig) pair onto the per-thread
        //     deferred-creation queue. ──────────────────────────────────
        let handle_b = WindowHandle::open(WindowConfig::default().title("window-b"))
            .expect("WindowHandle::open with production dispatcher returns Ok");
        let window_b_id = handle_b.id();
        assert_ne!(
            window_b_id,
            WindowId::MAIN,
            "WindowHandle::open returns a fresh non-MAIN id (P1.13 invariant)"
        );

        // Pre-`window_created`: window B has no runtime in the
        // orchestrator. The deferred queue holds the request.
        assert!(
            !app.inner.has_runtime(window_b_id),
            "window B runtime not yet allocated (waits for window_created)"
        );

        // Drain the deferred queue (in production, this happens inside
        // `OpenAppHandler::about_to_wait` with `&ActiveEventLoop`
        // available). Q29 forbids constructing `&ActiveEventLoop` in
        // `cargo test` on macOS, hence the __test-support drain helper.
        let pending = drain_deferred_queue_for_test_support();
        assert_eq!(pending.len(), 1, "exactly one window-B request pending");
        for (id, config) in &pending {
            // In production: `OpenAppHandler::drain_pending_windows`
            // calls `event_loop.create_window(attrs)` to materialize
            // the OS window, THEN invokes `App::window_created`.
            // We skip the OS-level materialization and call the hook
            // directly — the per-window arena is the load-bearing
            // state for state-isolation; the OS-level winit window is
            // not exercised by this test. SA21: synthesize a handle
            // for the new id (registry-empty) so the callback wiring
            // gracefully no-ops.
            let h = empty_window_handle_for_test_support(*id);
            app.window_created(*id, config, &h);
        }
        assert!(
            app.inner.has_runtime(window_b_id),
            "window B runtime allocated by window_created"
        );

        // Sanity-check both bookkeeping handles are populated and
        // counters start at 0.
        assert_eq!(handles.count(window_a_id), 0, "window A initial count");
        assert_eq!(handles.count(window_b_id), 0, "window B initial count");

        // ── 5. Drive 50 clicks in window A; 30 clicks in window B. ────
        // The viewport size matches CounterRoot's preferred size so
        // the click position is inside the root's bounds.
        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let click_pos = Point::new(100.0, 100.0);
        let mut painter = MockPainter::default();
        let widget_a = handles.root_widget(window_a_id);
        let widget_b = handles.root_widget(window_b_id);

        // Per-window drain pattern: drain the TestSubscriber buffer
        // around each window's draw sequence so the `widget::paint`
        // count filter sees only that window's paints. (See module-
        // level note: `WidgetId` is per-arena, so two windows' roots
        // both have raw id = 1 — drain-between is the partitioning
        // primitive Phase 1 ships with.)
        let _ = subscriber_guard.subscriber_mut().drain();

        // Initial paint per window so bounds are populated for hit-test
        // (CounterRoot's `layout` populates the `WidgetBounds` sidecar
        // that the runtime's hit-test path consumes; without it, the
        // first click would hit nothing).
        app.draw(window_a_id, &mut painter, viewport);
        let initial_a_records = subscriber_guard.subscriber_mut().drain();
        let initial_paint_a = count_widget_paints_for_in_records(&initial_a_records, widget_a);
        assert!(
            initial_paint_a >= 1,
            "window A initial paint ran (got {initial_paint_a})"
        );

        app.draw(window_b_id, &mut painter, viewport);
        let initial_b_records = subscriber_guard.subscriber_mut().drain();
        let initial_paint_b = count_widget_paints_for_in_records(&initial_b_records, widget_b);
        assert!(
            initial_paint_b >= 1,
            "window B initial paint ran (got {initial_paint_b})"
        );

        // ── 5a. Warmup phase (P1.6.1 D2; PLAN §8.2 multi-window #7).
        //     Drive WARMUP_FRAMES_PER_WINDOW full click cycles
        //     (MouseDown+MouseUp+draw) per window so the per-event
        //     allocator path (TestSubscriber record buffer, span
        //     field-value Strings, dispatcher three-phase span tree,
        //     signal::set + derived::recompute paths) settles before
        //     the post-warmup RSS sample. The warmup writes
        //     increment the per-window counters; we reset them with
        //     `count_signal.set(0)` after warmup so the assertion's
        //     expected `count_a == 50` / `count_b == 30` invariants
        //     hold. The TestSubscriber buffer is drained between to
        //     keep the post-warmup `widget::paint` partitioning
        //     accurate. ────────────────────────────────────────────
        let warmup_paints = drive_clicks(
            &mut app,
            window_a_id,
            WARMUP_FRAMES_PER_WINDOW,
            click_pos,
            viewport,
            &mut painter,
        );
        let warmup_paints_b = drive_clicks(
            &mut app,
            window_b_id,
            WARMUP_FRAMES_PER_WINDOW,
            click_pos,
            viewport,
            &mut painter,
        );
        // Drain warmup records before the assertion phase so the
        // per-window paint partitioning logic only counts the
        // assertion's clicks. Explicit drop: the owned `Vec` is
        // released before the warmup_rss sample.
        drop(subscriber_guard.subscriber_mut().drain());

        // Reset both counters so the assertion phase's `count_a == 50`
        // / `count_b == 30` invariants hold. Use the per-window Signal
        // (held in `handles`) — `set_count` writes via the signal API;
        // `flush_signals` propagates the write. The post-flush drain
        // discards the signal::set + downstream records produced by
        // the reset itself.
        handles.set_count(window_a_id, 0);
        handles.set_count(window_b_id, 0);
        if let Some(rt_a) = app.inner.runtime_mut(window_a_id) {
            let _ = rt_a.flush_signals();
        }
        if let Some(rt_b) = app.inner.runtime_mut(window_b_id) {
            let _ = rt_b.flush_signals();
        }
        drop(subscriber_guard.subscriber_mut().drain());

        let warmup_rss = rss_bytes().unwrap_or(baseline_rss);
        eprintln!(
            "[phase1-multi-window] post-warmup RSS = {warmup_rss} bytes \
             (warmup_frames_per_window={WARMUP_FRAMES_PER_WINDOW}, \
              warmup_paints_a={warmup_paints} warmup_paints_b={warmup_paints_b})"
        );

        // Confirm the counter reset took effect (state-isolation
        // invariant: warmup must be side-effect-free w.r.t. the
        // assertion's count_a == 50 / count_b == 30 expectations).
        assert_eq!(
            handles.count(window_a_id),
            0,
            "warmup counter reset must leave window A at 0"
        );
        assert_eq!(
            handles.count(window_b_id),
            0,
            "warmup counter reset must leave window B at 0"
        );

        // 50 clicks in window A → 50 paints (one per draw).
        let paints_a_clicks =
            drive_clicks(&mut app, window_a_id, 50, click_pos, viewport, &mut painter);
        let a_records = subscriber_guard.subscriber_mut().drain();
        let paint_a_clicks_observed = count_widget_paints_for_in_records(&a_records, widget_a);
        assert_eq!(
            paints_a_clicks, 50,
            "drive_clicks issued 50 paints for window A"
        );
        assert_eq!(
            paint_a_clicks_observed as u64, paints_a_clicks,
            "window A `widget::paint` count {paint_a_clicks_observed} != \
             drive_clicks-issued {paints_a_clicks}"
        );

        // 30 clicks in window B → 30 paints.
        let paints_b_clicks =
            drive_clicks(&mut app, window_b_id, 30, click_pos, viewport, &mut painter);
        let b_records = subscriber_guard.subscriber_mut().drain();
        let paint_b_clicks_observed = count_widget_paints_for_in_records(&b_records, widget_b);
        assert_eq!(
            paints_b_clicks, 30,
            "drive_clicks issued 30 paints for window B"
        );
        assert_eq!(
            paint_b_clicks_observed as u64, paints_b_clicks,
            "window B `widget::paint` count {paint_b_clicks_observed} != \
             drive_clicks-issued {paints_b_clicks}"
        );

        // Drain any pending signals — `App::draw` already calls
        // `flush_signals` internally, but the final write may still be
        // pending if the click handler scheduled it.
        if let Some(rt_a) = app.inner.runtime_mut(window_a_id) {
            let _ = rt_a.flush_signals();
        }
        if let Some(rt_b) = app.inner.runtime_mut(window_b_id) {
            let _ = rt_b.flush_signals();
        }

        // ── 6. State-isolation assertions per PLAN §8.2 line 985. ─────
        let count_a = handles.count(window_a_id);
        let count_b = handles.count(window_b_id);

        assert_eq!(
            count_a, 50,
            "window A counter {count_a} != 50 — cross-contamination from window B?"
        );
        assert_eq!(
            count_b, 30,
            "window B counter {count_b} != 30 — cross-contamination from window A?"
        );

        // Per-window paint counts via per-drain `widget::paint` named
        // span filter: 1 + 50 for A, 1 + 30 for B.
        let paint_a_total = (initial_paint_a + paint_a_clicks_observed) as u64;
        let paint_b_total = (initial_paint_b + paint_b_clicks_observed) as u64;
        assert!(
            paint_a_total >= 51,
            "window A `widget::paint` total {paint_a_total} < 51 (initial + 50 clicks)"
        );
        assert!(
            paint_b_total >= 31,
            "window B `widget::paint` total {paint_b_total} < 31 (initial + 30 clicks)"
        );
        let total_paints = paint_a_total + paint_b_total;
        let expected_paints =
            (initial_paint_a as u64 + initial_paint_b as u64) + paints_a_clicks + paints_b_clicks;
        assert_eq!(
            total_paints, expected_paints,
            "per-window `widget::paint` counts (a={paint_a_total} b={paint_b_total}) don't sum \
             to expected total {expected_paints} — orphan paint somewhere?"
        );

        // ── 7. Close window A; verify window B still works. Drain
        //     between to isolate the post-close paint count. ───────────
        let _ = subscriber_guard.subscriber_mut().drain();

        let close_decision = app.on_window_close(window_a_id);
        assert!(
            close_decision,
            "default WidgetApp::on_window_close returns true (per ARCH §11.2 / P0.5 default)"
        );
        assert!(
            !app.inner.has_runtime(window_a_id),
            "window A runtime dropped after on_window_close"
        );
        assert!(
            app.inner.has_runtime(window_b_id),
            "window B runtime preserved after window A closed"
        );

        // One more click in window B — assert count_b advances to 31.
        let _ = drive_clicks(&mut app, window_b_id, 1, click_pos, viewport, &mut painter);
        if let Some(rt_b) = app.inner.runtime_mut(window_b_id) {
            let _ = rt_b.flush_signals();
        }
        let count_b_after = handles.count(window_b_id);
        assert_eq!(
            count_b_after, 31,
            "window B counter {count_b_after} != 31 — window B lost functionality after window A closed?"
        );

        // Window B's `widget::paint` count grew by ≥1 after the post-
        // close click; window A is gone (no further paints — the
        // runtime was dropped). Drain captures the post-close
        // sequence: zero records for widget_a (its arena is dropped),
        // ≥1 record for widget_b.
        let post_close_records = subscriber_guard.subscriber_mut().drain();
        let paint_a_post_close = count_widget_paints_for_in_records(&post_close_records, widget_a);
        let paint_b_post_close = count_widget_paints_for_in_records(&post_close_records, widget_b);
        assert!(
            paint_b_post_close >= 1,
            "window B `widget::paint` did not advance after post-close click \
             (got {paint_b_post_close})"
        );
        // Window A's runtime is dropped; the post-close click only
        // targets window B. Note: filter-by-`widget_id` cannot
        // distinguish the dropped A's id (1) from B's id (also 1) —
        // the post-close drain contains ONLY window B's events
        // (dropped A's runtime emits none), so paint_a_post_close
        // equals paint_b_post_close (both filter to the same records).
        // This is a property of the WidgetId-collision caveat; the
        // load-bearing isolation witness is `count_b_after == 31`
        // above, not the trace-event count.
        eprintln!(
            "[phase1-multi-window] widget::paint post-close drain: a={paint_a_post_close} b={paint_b_post_close} \
             (A's runtime dropped — post-close-drained records are window B's only; \
             id=1 collision means the filter sees the same B-only set under both labels)"
        );

        // ── 8. Drop every owned `Vec<TraceRecord>` collected
        //     above (initial_a_records, initial_b_records, a_records,
        //     b_records, post_close_records) AND drain the
        //     TestSubscriber's residual buffer before the final RSS
        //     sample. Without this drop, the post-warmup growth
        //     reflects the persistent record buffers' allocator
        //     reservation (~5 KB / record × ~80 click cycles × 10
        //     records / cycle ≈ 400 KB), which is bookkeeping the
        //     stability assertion is not designed to catch. P0.3's
        //     `drain` returns owned records that drop here. ────────
        drop(initial_a_records);
        drop(initial_b_records);
        drop(a_records);
        drop(b_records);
        drop(post_close_records);
        let _drained = subscriber_guard.subscriber_mut().drain();
        drop(_drained);

        // ── 9. Post-warmup + final RSS samples. The load-bearing
        //     assertion is post-warmup stability per PLAN §8.2
        //     multi-window #7 (P1.6.1 D2): `final_rss <= warmup_rss +
        //     POST_WARMUP_GROWTH_BOUND_BYTES`. We sampled
        //     `warmup_rss` after the per-window warmup draws above
        //     (step 5a). `baseline_rss` / `growth_mb` are diagnostic
        //     only — they no longer drive an assertion. ───────────
        let final_rss = rss_bytes().unwrap_or(warmup_rss);
        let growth = final_rss.saturating_sub(baseline_rss);
        let growth_mb = growth as f64 / 1_048_576.0;
        let post_warmup_growth = final_rss.saturating_sub(warmup_rss);
        eprintln!(
            "[phase1-multi-window] RSS samples — baseline={baseline_rss} bytes, \
             warmup={warmup_rss} bytes, final={final_rss} bytes; \
             baseline-to-final growth = {growth} bytes ({growth_mb:.3} MB, diagnostic only); \
             post-warmup growth = {post_warmup_growth} bytes (bound={POST_WARMUP_GROWTH_BOUND_BYTES})"
        );

        // ── 10. Cleanup: clear the dispatcher state so subsequent
        //     tests on this worker thread see a fresh per-thread state. ─
        drop(app);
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

        // ── 11. Restore prior panic hook + final assertions. ──────────
        panic::set_hook(prior_hook);

        assert!(
            !panicked.load(Ordering::SeqCst),
            "panics caught during multi-window run"
        );
        // PLAN §8.2 multi-window #7 (post-SA66 stability semantic) —
        // "Stable RSS post-warmup. Sample RSS at end-of-warmup
        // (≥50 frames) and end-of-test. Assert `final_rss <=
        // warmup_rss + POST_WARMUP_GROWTH_BOUND_BYTES`." The
        // assertion answers "does memory grow per frame post-warmup?"
        // — bound exceeded means yes; likely culprit is a
        // signal-subscription leak (P1.12 / ARCH §4.3
        // auto-unregister-on-drop), per-window arena leak after
        // close, or per-frame allocation the allocator never
        // reclaims.
        //
        // **Sibling ship-gate relationship.** This bound (1 MiB)
        // matches `tests/phase1_counter_e2e.rs`'s
        // `POST_WARMUP_GROWTH_BOUND_BYTES` exactly — same
        // numeric value, same rationale, same allocator-tolerance
        // semantic. The two Phase-1 ship-gates share a single
        // post-warmup-growth contract; if the contract changes
        // for one, it must change for both atomically per AP#7.
        // See SA66 ledger entry in `docs/build/questions.md` for
        // the widening rationale (95-run reproduction surfaced
        // ~37% dev / ~9% release flake under the original 200 KB
        // bound; widened to 1 MiB to match the counter ship-gate
        // precedent per P1.6.1 Decision 2).
        assert!(
            post_warmup_growth <= POST_WARMUP_GROWTH_BOUND_BYTES,
            "Post-warmup RSS growth {post_warmup_growth} bytes exceeds the \
             {POST_WARMUP_GROWTH_BOUND_BYTES}-byte stability bound \
             (warmup_rss={warmup_rss} bytes, final_rss={final_rss} bytes). \
             The Phase-1 multi-window ship-gate answers \"does memory grow per \
             frame post-warmup?\" — bound exceeded means yes. Likely culprits: \
             a signal-subscription leak (P1.12 / ARCH §4.3 \
             auto-unregister-on-drop), a per-window arena leak after \
             on_window_close, or a per-frame allocation the allocator never \
             reclaims. (Bound widened from 200 KB to 1 MiB in SA66 to match \
             the `tests/phase1_counter_e2e.rs` precedent per P1.6.1 \
             Decision 2 — see `docs/build/questions.md` SA66 ledger.)"
        );

        // Drop the dispatcher registry guard — releases the per-thread
        // dispatcher install. The `_registry` binding's RAII Drop
        // happens at the end of the closure scope.
        drop(_registry);
        // Drop the TestSubscriber guard — restores the prior global
        // subscriber slot.
        drop(subscriber_guard);

        // Reference the WidgetId import to keep it pinned. WidgetId is
        // re-exported from `openapp-widget`; touching it here keeps the
        // import surface honest with `cargo clippy --tests`.
        let _ = NonZeroU64::new(1).map(WidgetId::from_raw);

        eprintln!("[phase1-multi-window] PASS");
    });
}
