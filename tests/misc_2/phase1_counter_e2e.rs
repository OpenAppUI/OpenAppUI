//! tests/phase1_counter_e2e.rs
//!
//! Phase 1 ship-gate #1 per `docs/PLAN.md` §8.2 lines 967–979. **Phase 1
//! ships when this test (plus `tests/phase1_multi_window.rs`) goes
//! green.**
//!
//! ## What this asserts
//!
//! 1. **Zero panics** caught via `std::panic::set_hook` covering the
//!    1000-click synthetic loop. Any panic during dispatch / paint flips
//!    the flag and the final assertion fails.
//! 2. **Final `count` value matches click count (1000).**
//! 3. **`derived::recompute` named-event count == 1000.** P1.5.2 wires
//!    the canonical `derived::recompute` event at the recompute site
//!    in `openapp-signals::graph::run_computation` (per ARCH §15.2 +
//!    PLAN §8.2 #1 + Q43 / Staff Adj 9). The integer-to-string mapping
//!    on the count-display derived signal is injective, so each
//!    `count.update(|c| *c += 1)` fires the derived recompute exactly
//!    once. P1.1 memoizes (Q31 `T: PartialEq`); the per-click count
//!    is therefore exactly 1.
//! 4. **`signal::set` named-event count == 1000.** Each click
//!    dispatches a `MouseUp` to the Button, which fires `on_click` →
//!    `count.update(|c| *c += 1)` → one `signal::set` event. (The
//!    initial `Signal::new(0)` also emits a `signal::set` we drain
//!    before the click loop.)
//! 5. **`event::dispatch` parent-span count == 1000** (one per real
//!    click; the noop priming MouseMove on tick 0 hits no widget so
//!    the dispatcher short-circuits before opening the parent span,
//!    per `crates/openapp-widget/src/dispatch.rs` rustdoc §"Empty
//!    target_path"). Filtered to **production-only** spans (those
//!    carrying the `target_widget` attribute) — `run_synthetic.rs`
//!    also emits an `event::dispatch` span around `app.on_event`
//!    (the synthetic harness's pre-existing emit), but it carries no
//!    attributes; the filter discriminates.
//! 6. **`widget::paint` parent-span count == 1001** (one per
//!    `App::draw` per frame; the noop priming tick still draws).
//! 7. **`layout::pass` per Q47 binding (Staff Adj 9):** asserts the
//!    **actual** count, not the PLAN §8.2 line 975 "0 per click"
//!    claim. Post-P4.15 (Taffy migration) the runtime emits one
//!    per-frame `layout::pass` span (which replaced the retired
//!    per-widget `widget::layout` span), so the count is == one per
//!    counted frame (one `layout::pass` per draw). The deviation is
//!    recorded in the impl doc.
//! 8. **Stable RSS post-warmup** (P1.6.1 D1; PLAN §8.2 #7 stability
//!    semantic). Sample RSS at the WARMUP_FRAMES boundary
//!    (`warmup_rss`) and at end-of-test (`final_rss`); assert
//!    `final_rss <= warmup_rss + POST_WARMUP_GROWTH_BOUND_BYTES`
//!    (1 MiB allocator slop tolerance — see the const docblock for
//!    rationale). The bounded-memory `CountingSubscriber` (atomic
//!    counters per pinned span name + a single `AtomicU64`
//!    warmup-RSS witness + an `AtomicBool` warmup gate) keeps
//!    per-event cost at one atomic add — no record buffer
//!    retained. The `TestSubscriber` use here is limited to the
//!    install/uninstall lifecycle witness; the bulk of counting
//!    runs against `CountingSubscriber` so the assertion measures
//!    framework state, not test-side capture buffers. The
//!    subscriber's warmup gate (flipped on observing the `frame`
//!    span at `tick == WARMUP_FRAMES`) gates counting so warmup
//!    clicks are excluded from the per-click invariant counters
//!    while still exercising the same allocator path.
//! 9. **(Deferred — recorded only)** Final pixel-buffer SHA-256
//!    checksum per PLAN §8.2 line 977. The synthetic painter is
//!    no-op; the checksum is recorded to stderr. A future replay-
//!    painter card pins via `PHASE1_COUNTER_E2E_CHECKSUM`.
//!
//! ## Tick / event semantics
//!
//! `run_synthetic` distributes events round-robin across ticks. Tick 0
//! fires a noop `MouseMove` (lands outside everything); ticks 1..1000
//! each fire one `MouseUp { pos: button_center, button: Left }` which
//! routes to `Button::handle` and runs `on_click`.
//!
//! ## Cross-card seam (Q19 / Q43 / Q46 / Q47)
//!
//! - Drives the framework via `openapp_platform::run_synthetic` per
//!   Staff Adjudication 2 §Q19.
//! - The named events queried here come from P1.5.2's emit sites in
//!   `openapp-signals` and `openapp-widget` per Q43 / Staff Adj 9.
//! - Q46 binding: `event::dispatch` is one parent span + three sub-
//!   spans (`event::dispatch::capture` / `::target` / `::bubble`).
//!   This test asserts only the parent count; the sub-spans live
//!   nested under it for Phase-2+ devtools to read.
//! - Q47 binding: `widget::layout` count is asserted actual, not 0.
//!
//! ## Thread affinity (Q27)
//!
//! `openapp-trace`'s SAFETY contract requires that `set_subscriber`
//! and every subsequent `dispatch` run on the same thread. The test
//! installs the subscriber on the singleton-worker thread and then
//! drives `run_synthetic` on the same thread, satisfying the
//! contract by construction.

#![allow(clippy::cast_precision_loss)]

use std::panic;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

// Pull every Phase-1 widget/runtime/signal type through the umbrella
// (`openapp::*`) so the workspace-tests crate does not depend on the
// `openapp-widget` / `openapp-widgets` / `openapp-layout` direct
// dev-deps whose `path = "."` __test-support self-refs trigger the
// `[bans] wildcards = "deny"` rule in `deny.toml`.
use openapp::{
    button, column, derived, text, Modifiers, MouseButton, Point, Signal, SignalScope, Size,
    UiEvent, WidgetApp, WindowConfig,
};

use openapp_platform::run_synthetic::run_synthetic;
use openapp_trace::{set_subscriber, Subscriber, TestSubscriber, Trace, TraceKind};
use sha2::Digest;
use sysinfo::{Pid, ProcessRefreshKind, RefreshKind, System};

/// Atomic counters indexed by named-event name (P1.5.2 vocabulary). The
/// six pinned events are PLAN §8.2 #1's invariants: `signal::set`,
/// `derived::recompute`, `effect::run`, `event::dispatch` (production-
/// attributed only), `widget::paint`, `layout::pass` (post-P4.15 Taffy
/// migration replaced the per-widget `widget::layout` span with this
/// per-frame layout span). Memory cost is fixed (six `AtomicUsize`s)
/// regardless of click count, so RSS is unaffected by trace volume.
struct EventCounters {
    /// One-shot `signal::set` events from `Signal::set` / `Signal::update`.
    signal_set: AtomicUsize,
    /// One-shot `derived::recompute` events from the graph's flush
    /// fixed-point loop.
    derived_recompute: AtomicUsize,
    /// One-shot `effect::run` events from effect closure invocations.
    effect_run: AtomicUsize,
    /// `event::dispatch` parent-span enters with the `target_widget`
    /// attribute set (production-side; filters out the synthetic
    /// harness's attribute-less `event::dispatch` span around
    /// `app.on_event`).
    event_dispatch_production: AtomicUsize,
    /// `paint::idle_skip` events — steady-idle frames that ran NO
    /// paint walk (ARCH §15.3: emitted in place of the per-widget
    /// spans + `frame::complete` when the engaged `DamageSet` is
    /// empty and the frame fingerprint is unchanged). Counted so the
    /// per-frame paint accounting below stays an IDENTITY instead of
    /// silently absorbing skipped frames.
    paint_idle_skip: AtomicUsize,
    /// `widget::paint` span enters at the runtime's paint traversal.
    widget_paint: AtomicUsize,
    /// `layout::pass` span enters at the runtime's per-frame layout
    /// pass (post-P4.15 Taffy migration this replaced the per-widget
    /// `widget::layout` span; one `layout::pass` per frame, not one
    /// per widget). Q47 binding: assert the actual count (Phase-1
    /// runs a layout pass every frame).
    widget_layout: AtomicUsize,
}

/// Bounded-memory `openapp-trace` subscriber for the Phase-1 ship-
/// gate. Counts the six P1.5.2 named events without retaining the
/// full record buffer. `event::dispatch` is partitioned into
/// production (filter on `target_widget` attribute presence) vs
/// synthetic-harness-only counts.
///
/// Per P1.6.1 RSS-stability (PLAN §8.2 #7): the subscriber gates
/// counting on a warmup boundary. The `frame` span carries a `tick`
/// field; when the subscriber observes `tick == WARMUP_FRAMES`, it
/// (a) samples RSS into `warmup_rss` and (b) flips `in_warmup` to
/// false so subsequent events are counted. Events observed during
/// warmup (tick < WARMUP_FRAMES) are NOT counted — this preserves
/// the per-click invariants (`derived_recompute_total ==
/// TOTAL_CLICKS` etc.) regardless of how many warmup clicks the
/// test drives. The sampling happens on the same singleton worker
/// thread that runs `run_synthetic`, so RSS reading is
/// well-formed.
struct CountingSubscriber {
    display_comp_id: u64,
    counters: Arc<EventCounters>,
    /// RSS sample at the end-of-warmup boundary. Subscriber writes
    /// once when `frame` span enters with `tick == WARMUP_FRAMES`;
    /// test reads after `run_synthetic` returns.
    warmup_rss: Arc<AtomicU64>,
    /// `true` until the subscriber observes the WARMUP_FRAMES
    /// boundary. While `true`, the per-event counters are NOT
    /// incremented — the assertion phase counters partition cleanly
    /// to "clicks made during the assertion phase only."
    in_warmup: Arc<AtomicBool>,
}

impl Subscriber for CountingSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        match trace {
            Trace::SpanEnter { name, fields, .. } => {
                if name == "frame" {
                    // P1.6.1 RSS-stability boundary. The synthetic
                    // harness's `frame` span carries the tick number;
                    // at WARMUP_FRAMES, sample RSS once and flip the
                    // `in_warmup` gate so subsequent counters stop
                    // ignoring events.
                    for (k, v) in fields {
                        if *k == "tick" {
                            if let openapp_trace::FieldValue::U64(tick) = v {
                                if *tick == WARMUP_FRAMES
                                    && self.warmup_rss.load(Ordering::Relaxed) == 0
                                {
                                    let sample = rss_bytes().unwrap_or(0);
                                    let _ = self.warmup_rss.compare_exchange(
                                        0,
                                        sample,
                                        Ordering::Relaxed,
                                        Ordering::Relaxed,
                                    );
                                    self.in_warmup.store(false, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                    // `frame` itself is not a counted span.
                    return;
                }

                // All other counters skip warmup-phase events.
                if self.in_warmup.load(Ordering::Relaxed) {
                    return;
                }

                // Q47 / Q46 partitioning of `event::dispatch`:
                // production emits with `target` + `kind`; the synthetic
                // harness emits with no attributes (besides `file`/`line`
                // synthesized by the macro).
                //
                // P4.4.5 (F9 §15.3 field-key reconciliation) renamed the
                // production discriminator field `target_widget` → `target`
                // (`dispatch.rs:141`). This consumer must read the current
                // `target` spelling; the assertion (exactly `tc` production
                // dispatches) is unchanged — only the field name that
                // identifies a production dispatch moved.
                if name == "event::dispatch" {
                    let has_target_widget = fields.iter().any(|(k, _)| *k == "target");
                    if has_target_widget {
                        self.counters
                            .event_dispatch_production
                            .fetch_add(1, Ordering::Relaxed);
                    }
                } else if name == "widget::paint" {
                    self.counters.widget_paint.fetch_add(1, Ordering::Relaxed);
                } else if name == "layout::pass" {
                    // P4.15 (Taffy migration) retired the per-widget
                    // `widget::layout` span; the runtime now opens exactly
                    // one `layout::pass` span per frame (the Step-6 layout
                    // pass at `runtime.rs:11346`, unconditional — it fires
                    // even on paint-idle-skip frames since the skip gate is
                    // inside the paint pass, not the layout pass). The
                    // `widget_layout` counter is repurposed to count this
                    // per-frame `layout::pass` span (1/frame, not 3/frame).
                    self.counters.widget_layout.fetch_add(1, Ordering::Relaxed);
                } else if name == "derived::recompute"
                    && display_comp_matches(fields, self.display_comp_id)
                {
                    // P4.4.3 converted `derived::recompute` from an
                    // event to a span (ARCH §contract table, kind=span).
                    // One SpanEnter per re-execution — same per-invocation
                    // count the prior Event emission produced.
                    self.counters
                        .derived_recompute
                        .fetch_add(1, Ordering::Relaxed);
                } else if name == "effect::run" {
                    // P4.4.3 converted `effect::run` from an event to a
                    // span (ARCH §contract table, kind=span). One
                    // SpanEnter per effect run.
                    self.counters.effect_run.fetch_add(1, Ordering::Relaxed);
                }
                // The three sub-spans `event::dispatch::capture` /
                // `::target` / `::bubble` are observed but not
                // counted here — Phase-2 devtools is the consumer.
            }
            Trace::Event { name, .. } => {
                if self.in_warmup.load(Ordering::Relaxed) {
                    return;
                }
                if name == "signal::set" {
                    self.counters.signal_set.fetch_add(1, Ordering::Relaxed);
                } else if name == "paint::idle_skip" {
                    // Steady-idle skip frames (ARCH §15.3) — EVENT kind,
                    // counted for the widget::paint accounting identity.
                    self.counters
                        .paint_idle_skip
                        .fetch_add(1, Ordering::Relaxed);
                }
                // `derived::recompute` / `effect::run` are SPANS as of
                // P4.4.3 — counted in the `Trace::SpanEnter` arm above.
                // `signal::set` remains an event (ARCH §contract table).
            }
            Trace::SpanExit { .. } => {}
        }
    }
}

/// Total click count per the PLAN §8.2 line 967 verbatim spec
/// ("synthesizes 1000 button clicks").
///
/// Inner-loop scaling: `OPENAPP_STRESS_DIVISOR=N` divides the count by
/// N (N >= 1, integer). Default 1 = full 1000. Used by
/// scripts/staff_test.sh --fast for fast-feedback iteration; the
/// full-fidelity invocation leaves the env var unset.
fn total_clicks() -> usize {
    1000 / stress_divisor()
}

fn stress_divisor() -> usize {
    use std::sync::OnceLock;
    static D: OnceLock<usize> = OnceLock::new();
    *D.get_or_init(|| {
        std::env::var("OPENAPP_STRESS_DIVISOR")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|d| *d >= 1)
            .unwrap_or(1)
    })
}

/// Number of warmup ticks before the click-loop assertion phase.
/// The RSS-stability assertion samples at this boundary so the
/// allocator's per-click slack (TestSubscriber records, derived
/// recomputed strings, signal::set events) has time to settle. Per
/// PLAN §8.2 #7 (P1.6.1 D1) — "Sample RSS at end-of-warmup (≥100
/// frames)". The warmup ticks fire **real clicks** so the per-click
/// allocator path is fully exercised before warmup_rss is sampled;
/// the `CountingSubscriber` ignores events emitted while `tick <
/// WARMUP_FRAMES` so the per-click invariant counters remain pinned
/// against TOTAL_CLICKS (the assertion-phase click count).
const WARMUP_FRAMES: u64 = 200;

/// Post-warmup RSS growth bound in bytes. The assertion form is
/// `final_rss <= warmup_rss + POST_WARMUP_GROWTH_BOUND_BYTES`.
/// 1 MiB (1_048_576 bytes) is a slack tolerance for the macOS
/// allocator's page-granular reservation shrink/grow under the
/// post-warmup click loop. The semantic is *post-warmup stability*
/// (a clean-code framework returns to a near-fixed RSS once the
/// allocator settles), NOT a budget for absolute RSS — see PLAN
/// §8.2 #7 (P1.6.1 D1).
///
/// **Why 1 MiB.** Empirical macOS-allocator variance across 30+
/// release runs during P1.6.1 development: post-warmup growth ranged
/// 16 KiB–725 KiB, with ~80% of runs at 16–80 KiB and a long-tail
/// of pages-not-released-back-to-OS bursts up to ~720 KiB. The bound
/// must clear the long-tail to satisfy AC #20 (3-of-3 release
/// determinism); 1 MiB pads above observed-max-≈720 KiB so the
/// 3-of-3 invariant holds across host-state variation. Within that
/// envelope a *real* per-frame leak (e.g., growing a Vec without
/// dropping it) would be ≥4 KB × 1000 frames = 4 MB and trip the
/// assertion immediately.
///
/// This is NOT the same shape as the prior 1 MB *total RSS growth*
/// budget the card retired (Pitfall 1) — that budget conflated
/// allocator state with per-frame growth and forced the body shape
/// to drop the Text widget (P1.5.5 D3). The post-warmup form is
/// agnostic to absolute RSS: a 50 MB stabilized baseline plus
/// ≤1 MB post-warmup churn passes; a 200 KB baseline plus
/// 4 MB monotonic per-frame growth fails.
const POST_WARMUP_GROWTH_BOUND_BYTES: u64 = 1_048_576;

/// Window content size — shared by the layout probe that finds the button
/// centre (`laid_out_button_center`) and the synthetic run.
const WINDOW_WIDTH: f32 = 320.0;
const WINDOW_HEIGHT: f32 = 200.0;

// ──────────────────────────────────────────────────────────────────────
// Singleton-worker thread routing.
// ──────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ──────────────────────────────────────────────────────────────────────
// RSS sampling helper (mirror P0.14).
// ──────────────────────────────────────────────────────────────────────

fn rss_bytes() -> Option<u64> {
    let mut sys =
        System::new_with_specifics(RefreshKind::new().with_processes(ProcessRefreshKind::new()));
    let pid = Pid::from(std::process::id() as usize);
    sys.refresh_process(pid);
    sys.process(pid).map(sysinfo::Process::memory)
}

// ──────────────────────────────────────────────────────────────────────
// Per-batch event mix.
// ──────────────────────────────────────────────────────────────────────

fn build_batch_events(
    clicks: usize,
    prepend_noop: bool,
    warmup_frames: usize,
    button_center: Point,
) -> Vec<UiEvent> {
    let mut events = Vec::with_capacity(clicks + warmup_frames + usize::from(prepend_noop));
    // P1.6.1 D1: warmup events are **real clicks**. The
    // `CountingSubscriber` ignores all events with `tick <
    // WARMUP_FRAMES`, so warmup clicks contribute to the per-click
    // allocator path (signal::set, derived::recompute → `format!`
    // String allocation, `event::dispatch` parent + 3 sub-spans)
    // but NOT to the assertion-phase counters. This is the
    // architectural pattern the stability semantic requires: warmup
    // exercises the same allocator path the assertion phase will
    // hit, so warmup_rss reflects post-stable allocator state, not
    // a different baseline. Tick-0's primer keeps the event /
    // frame ratio at 1:1 (same as the original test).
    if prepend_noop {
        // Noop priming MouseMove at "outside the column" — at tick
        // 0 layout hasn't run yet, so this MouseMove hits no widget
        // and the dispatcher short-circuits without opening a
        // production parent span (matches the original test's
        // single-noop pattern). The `CountingSubscriber.in_warmup`
        // flag also ignores this tick's spans, so the noop is
        // doubly excluded from the assertion counters.
        events.push(
            openapp_platform::input_recipe::MouseMove {
                pos: Point::new(WINDOW_WIDTH - 1.0, WINDOW_HEIGHT - 1.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }
    // Warmup clicks: drive `warmup_frames - prepend_noop_count` real
    // MouseUp events at the button center. They DO increment the
    // per-window count signal (the post-P3.9 in-arena `text` widget's
    // derived display will recompute `format!("Count: N")` per
    // warmup click; the count signal will end the warmup phase at
    // `count == warmup_clicks`).
    // The test resets the count signal back to 0 after warmup via
    // a direct `count.set(0)` (__test-support write). The
    // `CountingSubscriber` ignores warmup-phase events.
    let warmup_clicks = warmup_frames.saturating_sub(usize::from(prepend_noop));
    for _ in 0..warmup_clicks {
        events.push(
            openapp_platform::input_recipe::MouseUp {
                pos: button_center,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }
    // Assertion-phase clicks. `CountingSubscriber.in_warmup` is
    // already false by the time these fire (the WARMUP_FRAMES
    // boundary flipped the flag), so per-click invariants count.
    for _ in 0..clicks {
        events.push(
            openapp_platform::input_recipe::MouseUp {
                pos: button_center,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }
    events
}

/// Centre of the "Increment" button's published bounds in the canonical body
/// (`column(text, button)`) at the test's window size, from a throwaway
/// headless mount of the same shape: the point the production hit-test
/// resolves to the button on this host's fonts. Runs before the
/// `CountingSubscriber` is installed, so it counts toward nothing.
fn laid_out_button_center() -> Point {
    let scope = SignalScope::new();
    let body = scope.run(|| {
        let display: openapp::ReadSignal<String> = derived(|| "Count: 0".to_owned());
        openapp_widget::build_arena::paint_build(|| {
            column().child(text(display)).child(button("Increment"))
        })
    });
    let mut harness = {
        let __w606_mount_app = WidgetApp::new_once(|| WidgetApp::root(body));
        let __w606_mount_size = Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        };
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
    let bounds = harness
        .find(openapp_platform::query::Query::label("Increment"))
        .unique_ax()
        .and_then(|hit| hit.bounds)
        .expect("the canonical body publishes the Increment button with bounds");
    Point::new(
        bounds.origin.x + bounds.size.width * 0.5,
        bounds.origin.y + bounds.size.height * 0.5,
    )
}

// ──────────────────────────────────────────────────────────────────────
// The single Phase-1 ship-gate test.
// ──────────────────────────────────────────────────────────────────────

/// The Phase-1 ship-gate test per PLAN.md §8.2 lines 967–979. **Phase 1
/// ships when this test goes green.**
#[test]
fn phase1_counter_e2e_validates_per_click_invariants() {
    on_main(run_phase1_counter_e2e);
}

#[allow(clippy::too_many_lines)]
fn run_phase1_counter_e2e() {
    // ── 0. Panic hook — flag any panic during the loop. ──────────────
    let panicked = Arc::new(AtomicBool::new(false));
    let panicked_ref = panicked.clone();
    let prior_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        panicked_ref.store(true, Ordering::SeqCst);
        eprintln!("[phase1-counter-e2e] PANIC: {info}");
    }));

    // ── 1. Construct the body inside a top-level SignalScope. ─────────
    let scope = SignalScope::new();
    let count: Signal<i32> = scope.run(|| Signal::new(0_i32));

    // Build the widget tree + the count-display derived signal. The
    // derived signal is what PLAN §8.2 line 974's `derived::recompute`
    // verbatim sketch names; P1.5.2's emission at the recompute site
    // makes the per-click named-event count match.
    //
    // **Phase-1.5 (P1.5.5 / Q39 Path B):** the body root is a `column`
    // with the button as a child. `WidgetApp::new_once(Box::new(body))`
    // routes through `WidgetArena::insert_dyn`, whose
    // `register_children` hook drains the column's inline child
    // (the button) into the arena and stores its id. The runtime's
    // hit-test then descends from the column root to the button via
    // the canonical `Widget::children` traversal — the Q39 Path A
    // "insert Button directly as arena root" workaround is removed.
    //
    // **P1.5.5-fix1 closure (P3.9 atomic AP#7).** The canonical body
    // shape `column().child(text(display)).child(button(...))` is
    // restored. The historical P1.5.5 deviation (Text held as
    // `_text_witness` outside the arena) was forced because the
    // per-frame `LaidOutParagraph` allocation tripped the SA32 1 MiB
    // RSS bound. Wave B's perf primitives (P3.6 read-tracking, P3.7
    // per-subtree dirty, P3.8 persistent Taffy, P3.9 DamageSet)
    // amortize that cost: per-subtree dirty discipline means
    // `count.update` writes propagate as `FieldTag::PaintOnly` to the
    // Text widget's `paint_dirty` only, NOT the column or the
    // button; the paint cache (P1.9.3) caches the rendered paragraph
    // unless the displayed glyphs change; the persistent Taffy
    // layout (P3.8) means no `taffy.clear()` per frame either. The
    // post-warmup RSS bound holds under the canonical shape.
    //
    // **Widget arena count update.** Pre-restoration: arena holds
    // `column + button` (2 widgets). Post-restoration: arena holds
    // `column + text + button` (3 widgets). The `widget::paint` and
    // `widget::layout` count assertions below are updated to reflect
    // 3 widgets per frame.
    let mut display_comp_id = None;
    let body = scope.run(|| {
        let registration = TestSubscriber::install();
        let display: openapp::ReadSignal<String> = derived({
            let count = count.clone();
            move || format!("Count: {}", count.get())
        });
        // Observe only this actual registration, before constructing Text's
        // independent prepared-geometry derived. No guessed computation ID.
        let ids: Vec<_> = registration
            .subscriber()
            .records()
            .iter()
            .filter(|record| {
                record.kind == TraceKind::SpanEnter && record.name == "derived::recompute"
            })
            .filter_map(|record| {
                record.fields.iter().find_map(|(key, value)| {
                    if key != "comp_id" {
                        return None;
                    }
                    match value {
                        openapp_trace::OwnedFieldValue::U64(id) => Some(*id),
                        _ => None,
                    }
                })
            })
            .collect();
        assert_eq!(
            ids.len(),
            1,
            "display registration must expose exactly one actual derived computation"
        );
        display_comp_id = Some(ids[0]);
        drop(registration);
        let count = count.clone();
        openapp_widget::build_arena::paint_build(|| {
            column().child(text(display)).child({
                let __w = button("Increment");
                __w.clicked().listen(move |_| count.update(|c| *c += 1));
                __w
            })
        })
    });

    // ── 2. Construct the orchestrator with the canonical column body.
    //    `WidgetApp::new` inserts the body via `WidgetArena::insert_dyn`,
    //    which triggers the P1.5.5 `register_children` migration so
    //    the column's button child lands in the arena and
    //    `Widget::children` (consumed by hit-test) returns its id.
    let app = WidgetApp::new_once(|| WidgetApp::root(body));

    // ── 3. Compute the canonical button-center click position. ──────
    //    From the laid-out tree, not a constant: the button sits under the
    //    count text, whose line height is the host font's (a hardcoded
    //    `y = 14` hit the button under CoreText and the text under
    //    fontconfig's DejaVu Sans — every click missed on Linux, lplat-20).
    let button_center = laid_out_button_center();

    // ── 4. Briefly install a `TestSubscriber` to validate the
    //     openapp-trace install/uninstall contract on this thread per
    //     Q27. Drop immediately so the long loop runs against the
    //     bounded-memory `CountingSubscriber`. ──────────────────────
    {
        let test_sub = TestSubscriber::install();
        drop(test_sub);
    }

    // Force-touch the `TraceKind` import so the module-level docs
    // remain meaningful — keeps the trace API surface explicitly
    // referenced from the ship-gate test even though `CountingSubscriber`
    // matches on `Trace` variants directly. Mirrors the Phase-0
    // pattern in `tests/p0_14_phase0_soak.rs`.
    let _kind_witness = TraceKind::SpanEnter;

    // ── 5. Baseline RSS sample — captured BEFORE installing the
    //     `CountingSubscriber`. Recorded for diagnostic reporting
    //     only; the load-bearing assertion below is post-warmup
    //     stability per PLAN §8.2 #7 (P1.6.1 D1). ──────────────────
    let baseline_rss = rss_bytes().unwrap_or(0);
    eprintln!("[phase1-counter-e2e] baseline RSS (pre-subscriber) = {baseline_rss} bytes");

    // ── 6. Install the bounded-memory CountingSubscriber. Six
    //     `AtomicUsize` counters + one `AtomicU64` warmup-RSS
    //     witness; no record buffer, no per-emit allocation. ──────
    let counters = Arc::new(EventCounters {
        signal_set: AtomicUsize::new(0),
        derived_recompute: AtomicUsize::new(0),
        effect_run: AtomicUsize::new(0),
        event_dispatch_production: AtomicUsize::new(0),
        widget_paint: AtomicUsize::new(0),
        paint_idle_skip: AtomicUsize::new(0),
        widget_layout: AtomicUsize::new(0),
    });
    let warmup_rss_slot: Arc<AtomicU64> = Arc::new(AtomicU64::new(0));
    let in_warmup_slot: Arc<AtomicBool> = Arc::new(AtomicBool::new(true));
    let counter_sub = CountingSubscriber {
        display_comp_id: display_comp_id.expect("display derived was registered"),
        counters: counters.clone(),
        warmup_rss: warmup_rss_slot.clone(),
        in_warmup: in_warmup_slot.clone(),
    };
    let _prev_sub = set_subscriber(Box::new(counter_sub));

    let wall_start = Instant::now();

    // Drive run_synthetic once with WARMUP_FRAMES + 1 noop primer +
    // TOTAL_CLICKS events × the same total ticks. Each tick fires
    // exactly one event (round-robin distribution when events.len()
    // == frames). The warmup phase runs first; the
    // `CountingSubscriber` samples RSS when it sees the `frame` span
    // enter at `tick == WARMUP_FRAMES`; the click loop then runs from
    // tick WARMUP_FRAMES+1 through tick total_ticks-1.
    let clicks = total_clicks();
    let total_ticks = (clicks + 1) as u64 + WARMUP_FRAMES;
    let events = build_batch_events(clicks, true, WARMUP_FRAMES as usize, button_center);
    let event_count = events.len();
    eprintln!(
        "[phase1-counter-e2e] driving run_synthetic: ticks={total_ticks} events={event_count} \
         warmup_frames={WARMUP_FRAMES} clicks={clicks}"
    );

    let report = run_synthetic(
        app,
        WindowConfig::default().size(Size {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
        }),
        events,
        total_ticks,
    )
    .expect("run_synthetic should not error on the Phase-1 click mix");
    let total_events_dispatched: u64 = report.events_dispatched;
    let total_paints: u64 = report.paints;
    let total_frames: u64 = report.frames;

    // Read the bounded-memory counters.
    let signal_set_total = counters.signal_set.load(Ordering::Relaxed) as u64;
    let derived_recompute_total = counters.derived_recompute.load(Ordering::Relaxed) as u64;
    let effect_run_total = counters.effect_run.load(Ordering::Relaxed) as u64;
    let event_dispatch_production_total =
        counters.event_dispatch_production.load(Ordering::Relaxed) as u64;
    let widget_paint_total = counters.widget_paint.load(Ordering::Relaxed) as u64;
    let paint_idle_skip_total = counters.paint_idle_skip.load(Ordering::Relaxed) as u64;
    let widget_layout_total = counters.widget_layout.load(Ordering::Relaxed) as u64;

    let wall_elapsed = wall_start.elapsed();
    let clicks_done = total_clicks();
    eprintln!(
        "[phase1-counter-e2e] loop done: ticks={} events={} paints={} wall={:.3}s",
        report.frames,
        report.events_dispatched,
        report.paints,
        wall_elapsed.as_secs_f64(),
    );

    // ── 7. Read the post-loop count value. ──────────────────────────
    let final_count = count.get();
    eprintln!(
        "[phase1-counter-e2e] final count={final_count} \
         signal_set={signal_set_total} derived_recompute={derived_recompute_total} \
         effect_run={effect_run_total} event_dispatch_production={event_dispatch_production_total} \
         widget_paint={widget_paint_total} widget_layout={widget_layout_total}"
    );

    // ── 8. (Deferred) Final pixel-buffer SHA-256. ─────────────────
    let final_buffer: Vec<u8> = Vec::new();
    let checksum = sha2::Sha256::digest(&final_buffer);
    let hex = format!("{checksum:x}");
    let expected =
        std::env::var("PHASE1_COUNTER_E2E_CHECKSUM").unwrap_or_else(|_| "<not_yet_pinned>".into());
    if expected != "<not_yet_pinned>" {
        assert_eq!(
            hex, expected,
            "final pixel-buffer checksum drift (got {hex}, expected {expected})"
        );
    } else {
        eprintln!("[phase1-counter-e2e] checksum (record this in CI env): {hex}");
    }

    // ── 9. Post-warmup + final RSS samples. The load-bearing
    //     assertion is post-warmup stability per PLAN §8.2 #7
    //     (P1.6.1 D1): `final_rss <= warmup_rss +
    //     POST_WARMUP_GROWTH_BOUND_BYTES`. The subscriber captured
    //     `warmup_rss` when it saw the `frame` span enter at
    //     `tick == WARMUP_FRAMES`. We retain `baseline_rss` /
    //     `growth_mb` for diagnostic logging only — they're no
    //     longer load-bearing. ───────────────────────────────────
    let warmup_rss = warmup_rss_slot.load(Ordering::Relaxed);
    let final_rss = rss_bytes().unwrap_or(warmup_rss);
    let growth = final_rss.saturating_sub(baseline_rss);
    let growth_mb = growth as f64 / 1_048_576.0;
    let post_warmup_growth = final_rss.saturating_sub(warmup_rss);
    eprintln!(
        "[phase1-counter-e2e] RSS samples — baseline={baseline_rss} bytes, \
         warmup={warmup_rss} bytes, final={final_rss} bytes; \
         baseline-to-final growth = {growth} bytes ({growth_mb:.3} MB, diagnostic only); \
         post-warmup growth = {post_warmup_growth} bytes (bound={POST_WARMUP_GROWTH_BOUND_BYTES})"
    );

    // ── 10. Restore the prior panic hook before assertions. ──────
    panic::set_hook(prior_hook);

    // Force-drop the scope last so its stored signals (the count
    // signal cell + every derived/effect registered inside it) are
    // alive through every assertion that reads them.
    let _scope = scope;

    // ── 11. Final assertions. ─────────────────────────────────────

    let tc = total_clicks();
    assert!(
        !panicked.load(Ordering::SeqCst),
        "one or more panics caught during the warmup + assertion run \
         (WARMUP_FRAMES={WARMUP_FRAMES} + total_clicks()={tc})"
    );

    // P1.6.1 D1: warmup phase produced WARMUP_FRAMES-many clicks
    // (minus 1 for the noop primer) ahead of the assertion phase.
    // `final_count` reflects warmup + assertion writes; the
    // `CountingSubscriber.in_warmup` gate ignored events emitted
    // during warmup, so the per-click invariants below pin only
    // assertion-phase events.
    let warmup_clicks = (WARMUP_FRAMES - 1) as i32;
    let counted_frames: u64 = total_frames.saturating_sub(WARMUP_FRAMES);

    // PLAN §8.2 line 976 — "Final count value matches click count".
    // Click count is warmup + assertion = WARMUP_FRAMES - 1 (noop) +
    // total_clicks() = expected final count.
    let expected_final_count = warmup_clicks + tc as i32;
    assert_eq!(
        final_count, expected_final_count,
        "final count {final_count} != {expected_final_count} \
         (warmup_clicks={warmup_clicks} + total_clicks()={tc}; \
          clicks_done_assertion_phase={clicks_done})"
    );

    // PLAN §8.2 line 974 — "Exactly one derived::recompute for the
    // count-display text's derived signal" — now wired via the
    // canonical named event (P1.5.2 / Q43 / Staff Adj 9). The
    // derived's registration-time recompute fires once at
    // construction (before the CountingSubscriber was installed —
    // see step 6 ordering). The subscriber gates per-click counters
    // on `in_warmup=false`, so warmup clicks (which DO drive the
    // derived) are not counted; only the TOTAL_CLICKS assertion
    // phase is. Memoization (Q31 `T: PartialEq`) + injective i32 →
    // String mapping ⇒ exactly TOTAL_CLICKS counted.
    assert_eq!(
        derived_recompute_total, tc as u64,
        "derived::recompute span count: expected {tc}, got \
         {derived_recompute_total} (one re-fire per `count.update` write \
         post-warmup; mismatch => P1.1 memoization regressed, the runtime \
         emitted spurious flushes, or the warmup gate failed to flip)"
    );

    // PLAN §8.2 line 972 — "signal::set event on count" — one per
    // click on the *count* signal. The named-event stream observes
    // every `signal::set` regardless of which signal it targets;
    // Button's `Widget::handle` also writes its three
    // internal `Signal<bool>` state-machine cells (`is_pressed.set`
    // on MouseUp, etc.) per `crates/openapp-widgets/src/button.rs:289–311`.
    // Per-click contribution: 1 user `count.update` + 1 Button
    // `is_pressed.set(false)` = 2. The `Signal::new(0_i32)` call
    // inside `scope.run` happens BEFORE the subscriber is installed,
    // so initialization is not counted. The warmup-gate ignores
    // warmup-phase signal::set events.
    //
    // Per-signal partitioning would require exposing `count`'s
    // slotmap id (currently `pub(crate)` in `openapp-signals` per
    // Q40); a future card adds `Signal::id_for_test_support` so
    // the assertion can pin "exactly TOTAL_CLICKS for the count
    // signal." For Phase 1.5 the lower bound + the
    // `derived::recompute == TOTAL_CLICKS` invariant together prove
    // the per-click `count.update` ran exactly once per click.
    assert!(
        signal_set_total >= tc as u64,
        "signal::set named-event count: expected ≥{tc} (one per \
         `count.update` write post-warmup, plus Button-internal state writes), got \
         {signal_set_total}"
    );

    // PLAN §8.2 line 971 — "event::dispatch span targeting the
    // button" — Q46 binding (Staff Adj 9): one parent span per real
    // click; the noop priming MouseMove on tick 0 hits no widget, so
    // `dispatch::dispatch` short-circuits before opening the parent
    // span. The warmup gate also excludes the noop tick. Filter on
    // `target_widget` attribute presence to exclude the synthetic
    // harness's attribute-less `event::dispatch` span around
    // `app.on_event`.
    assert_eq!(
        event_dispatch_production_total, tc as u64,
        "production-side event::dispatch parent-span count: expected {tc} \
         (one per assertion-phase click; warmup-gate excludes noop tick + warmup \
          clicks), got {event_dispatch_production_total}"
    );

    // PLAN §8.2 line 974 — "widget::paint span for the text widget".
    //
    // ── PR-on / PR-off reconciliation ────────────────────────────────
    // User directive: "shouldn't fail on PR-enabled, but still
    // behavior-test on no-partial-repaint; reconcile from there."
    //
    // `pr_on == true` when partial repaint is engaged (the DEFAULT;
    // production gate `openapp_paint::partial_repaint_engaged()` at
    // `crates/openapp-paint/src/damage.rs:84` reads the env with the same
    // `!= "0"` semantic). `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` turns
    // it OFF.
    //
    // The FUNCTIONAL per-click invariants above hold in BOTH modes and
    // are NOT gated: `derived::recompute == tc`, `signal::set >= tc`,
    // `event::dispatch (production) == tc`, `layout::pass ==
    // counted_frames`, and `final_count == expected_final_count`. The
    // ONLY assertion that is PR-sensitive is the per-frame
    // `widget::paint` SPAN COUNT — because partial repaint correctly
    // repaints only the DAMAGED widgets, so a click frame emits fewer
    // than 3 spans (the whole-canvas `* 3` proxy is only valid with
    // partial repaint OFF).
    let pr_on = std::env::var("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT")
        .map(|v| v.trim() != "0")
        .unwrap_or(true);

    // A counted frame either RUNS the paint walk or is an explicit
    // steady-idle skip frame (EMPTY DamageSet + unchanged fingerprint:
    // 0 spans, 1 `paint::idle_skip` event). `painted_frames` makes the
    // skipped frames explicit instead of silently absorbed.
    let painted_frames = counted_frames - paint_idle_skip_total;

    if pr_on {
        // PR-ON (default): assert the FUNCTIONAL behavior only — that
        // painting genuinely occurred (the per-click functional
        // invariants above already pin signal::set / derived::recompute
        // / event::dispatch / layout::pass). The whole-canvas `* 3` span
        // proxy is PR-INVALID: each assertion-phase click writes the
        // `count` signal → only the count-display `text` widget's
        // displayed glyphs change, so partial repaint's per-widget
        // `skip_self` gate repaints just the damaged widget + the
        // damaged ancestor(s) on its clip path and SKIPS the unchanged
        // widget. The observed, deterministic value is exactly 2
        // `widget::paint` spans per painted frame (the damaged `text` +
        // one damaged container), NOT 3 — the skipped clean widget
        // emits no span. We assert that REAL skip-self value (not the
        // stale `* 3`), which is the honest current-behavior oracle
        // under PR on and still catches a regression that drops the
        // damaged text (< 2/frame) or that stops skipping (== 3/frame,
        // i.e. partial repaint silently disengaged).
        const WIDGET_PAINT_SPANS_PER_PAINTED_FRAME_PR_ON: u64 = 2;
        let expected_widget_paint = painted_frames * WIDGET_PAINT_SPANS_PER_PAINTED_FRAME_PR_ON;
        assert_eq!(
            widget_paint_total, expected_widget_paint,
            "widget::paint span accounting (PR-ON, partial repaint engaged): expected \
             {expected_widget_paint} = painted_frames ({painted_frames} = counted_frames \
             {counted_frames} − idle_skips {paint_idle_skip_total}) × 2 widget::paint spans \
             per painted frame — a click damages only the count-display `text` widget, so \
             partial repaint's per-widget skip_self repaints the damaged text + one damaged \
             container and SKIPS the unchanged widget (non-idempotent pixels by design). \
             Got {widget_paint_total}. < painted_frames×2 => the damaged text stopped \
             painting; == painted_frames×3 => partial repaint silently disengaged."
        );
        // Also assert painting genuinely occurred at all (no all-skip
        // regression) — a direct functional witness independent of the
        // exact per-frame span count.
        assert!(
            widget_paint_total > 0,
            "PR-ON functional witness: painting must have occurred — widget::paint span \
             count is 0, meaning NO widget painted across {painted_frames} painted frames."
        );
    } else {
        // PR-OFF (env == "0"): KEEP the STRICT whole-frame oracle. With
        // partial repaint disabled the runtime re-clears + repaints the
        // WHOLE canvas every frame, so each painted click frame emits
        // exactly 3 `widget::paint` spans (column + text + button per the
        // post-P3.9 P1.5.5-fix1-closed canonical body shape). This is the
        // meaningful whole-frame oracle and is kept intact — a regression
        // that drops a widget from painted frames (the pre-P3.9 2-widget
        // body shape) trips it.
        let expected_widget_paint = painted_frames * 3;
        assert_eq!(
            widget_paint_total, expected_widget_paint,
            "widget::paint span accounting (PR-OFF strict): expected {expected_widget_paint} \
             = painted_frames ({painted_frames} = counted_frames {counted_frames} − \
             idle_skips {paint_idle_skip_total}) × 3 widgets in arena (column + text + button \
             per the post-P3.9 P1.5.5-fix1-closed canonical body shape; whole-canvas repaint \
             with partial repaint OFF), got {widget_paint_total}"
        );
    }

    // Painted-frame floor — mode-agnostic: every assertion-phase click
    // must produce a genuinely painted frame (only surplus noop frames
    // may idle-skip). A regression that idle-skips a frame that SHOULD
    // have painted is caught here in BOTH modes.
    assert!(
        painted_frames >= tc as u64,
        "painted-frame floor: every assertion-phase click ({tc}) must produce a \
         genuinely PAINTED frame — got only {painted_frames} painted of \
         {counted_frames} counted ({paint_idle_skip_total} idle-skipped). A click \
         frame idle-skipping means the click stopped dirtying the tree."
    );

    // PLAN §8.2 line 975 — "Zero `widget::layout` spans" was the
    // original (Phase-3-conditional) wording. Q47 binding (Staff Adj
    // 9): assert ACTUAL count for Phase 1.
    //
    // **P4.15 Taffy-migration re-anchor.** Pre-P4.15 the runtime
    // emitted one per-widget `widget::layout` span per arena widget
    // per frame, so the expected total was `3 * counted_frames`
    // (column + text + button). The Taffy migration retired the
    // per-widget layout span: the runtime now opens exactly ONE
    // `layout::pass` span per frame (the Step-6 layout pass at
    // `runtime.rs:11346`), regardless of arena widget count. The
    // span fires on EVERY frame (the `solve_skipped` clean-frame gate
    // lives inside `self.layout()` and only skips the Taffy solve
    // work — the `layout::pass` span still opens), so the expected
    // total is exactly `counted_frames` (1 per frame). The witness's
    // intent is unchanged: "the runtime runs a layout pass every
    // frame, and the count is asserted ACTUAL, not 0."
    let expected_widget_layout = counted_frames;
    assert_eq!(
        widget_layout_total, expected_widget_layout,
        "layout::pass span count (Q47 / post-P4.15 Taffy migration): expected \
         {expected_widget_layout} = counted_frames ({counted_frames}) × 1 `layout::pass` \
         span per frame (the per-frame layout pass that replaced the retired per-widget \
         `widget::layout` span), got {widget_layout_total}"
    );

    // `effect_run` count is Phase-1-shaped: any framework-internal
    // effects that re-fire during the loop bump it. The body
    // doesn't register any user-side effects, so `effect_run` is
    // bounded; we don't pin the count.
    eprintln!("[phase1-counter-e2e] effect_run total = {effect_run_total} (informational)");

    // PLAN §8.2 #7 (post-P1.6.1 stability semantic) — "Stable RSS
    // post-warmup. Sample RSS at end-of-warmup (≥100 frames) and
    // end-of-test. Assert `final_rss <= warmup_rss +
    // POST_WARMUP_GROWTH_BOUND_BYTES`." The assertion answers
    // "does memory grow per frame post-warmup?" — bound exceeded
    // means yes; likely culprit is a signal-subscription leak
    // (P1.12 / ARCH §4.3 auto-unregister-on-drop) or a per-frame
    // allocation that the allocator never reclaims.
    assert!(
        warmup_rss > 0,
        "post-warmup RSS sample missing — the CountingSubscriber did not \
         observe a `frame` span at tick=={WARMUP_FRAMES}. Check that \
         `run_synthetic` emits the `frame` span with a `tick` field per \
         openapp-platform/src/run_synthetic.rs (__test-support gate)."
    );
    assert!(
        post_warmup_growth <= POST_WARMUP_GROWTH_BOUND_BYTES,
        "Post-warmup RSS growth {post_warmup_growth} bytes exceeds the \
         {POST_WARMUP_GROWTH_BOUND_BYTES}-byte stability bound \
         (warmup_rss={warmup_rss} bytes, final_rss={final_rss} bytes). \
         The Phase-1 ship-gate answers \"does memory grow per frame \
         post-warmup?\" — bound exceeded means yes. Likely culprit: a \
         signal-subscription leak (P1.12 / ARCH §4.3 \
         auto-unregister-on-drop), or a per-frame allocation the \
         allocator never reclaims."
    );

    // Cross-check: synthetic harness's frame / paints / events
    // counts match its own SyntheticReport.
    assert!(total_frames > 0, "no frames reported by run_synthetic");
    assert!(total_paints > 0, "no paints reported by run_synthetic");
    assert_eq!(
        total_events_dispatched, event_count as u64,
        "expected {event_count} events dispatched (1 noop + {tc} MouseUp); got \
         {total_events_dispatched}"
    );

    eprintln!("[phase1-counter-e2e] PASS");
}

// Match the actual registered application display identity, not every internal
// framework derived computation that happens to run during the same frame.
fn display_comp_matches(fields: &[(&str, openapp_trace::FieldValue<'_>)], expected: u64) -> bool {
    fields.iter().any(|(name, value)| {
        *name == "comp_id"
            && matches!(value, openapp_trace::FieldValue::U64(actual) if *actual == expected)
    })
}

#[test]
fn display_comp_attribution_rejects_missing_wrong_and_mistyped_identity() {
    use openapp_trace::FieldValue;
    assert!(display_comp_matches(
        &[("comp_id", FieldValue::U64(17))],
        17
    ));
    assert!(!display_comp_matches(
        &[("comp_id", FieldValue::U64(18))],
        17
    ));
    assert!(!display_comp_matches(&[], 17));
    assert!(!display_comp_matches(
        &[("signal_id", FieldValue::U64(17))],
        17
    ));
    assert!(!display_comp_matches(
        &[("comp_id", FieldValue::Str("17"))],
        17
    ));
}
