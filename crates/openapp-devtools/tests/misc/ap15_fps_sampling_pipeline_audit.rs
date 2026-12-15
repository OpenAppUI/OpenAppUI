//! AP#15 diagnostic-first audit — FPS-overlay sampling pipeline.
//!
//! # User-reported defect (refined)
//!
//! Previous AP#15 audits (see `ap15_fps_overlay_silent_break_audit.rs`)
//! converged on a cross-window-repaint hypothesis (H6) and shipped
//! P4.2.0 + P4.2.0b closing the cross-window fan-out gap. Live binary
//! tracing then confirmed the entire mechanism chain works end-to-end:
//!
//! - DevTools FPS chip click flips the thread-local Cell.
//! - `mark_all_runtimes_needs_redraw` wakes both windows.
//! - Counter's `openapp_widget::WidgetApp::draw` runs.
//! - `paint_devtools_overlays` is invoked with `fps_on=true`.
//! - `FpsOverlay::paint` enters with `self.enabled=true`.
//!
//! But then: **`FpsOverlay::bars` returns an empty `Vec`** at
//! `crates/openapp-devtools/src/inner/overlays.rs:394` and the body
//! early-returns at line 396 with no pixels committed.
//!
//! This audit pins WHY `bars` is empty.
//!
//! # Hypothesis space — DATA-POPULATION layer (not mechanism)
//!
//! The mechanism is proven correct. The defect lives in how
//! frame-duration records do (or do not) reach the `DevToolsSubscriber`
//! ring that `FpsOverlay::bars` queries via
//! `FpsPane::frame_durations`.
//!
//! - **H_PRODUCER_MISSING**: No production code path emits the
//!   `SpanEnter { name == "frame" }` records that `FpsPane`'s filter
//!   requires. The only such emitter is `Runtime::tick`
//!   (`crates/openapp-widget/src/runtime.rs:6390`) which has zero
//!   production callers — only `HeadlessHarness::tick` and per-test
//!   wrappers. The production `winit` → `OpenAppHandler::draw` →
//!   `openapp_widget::WidgetApp::draw` path calls `runtime.flush_signals()` +
//!   `runtime.layout(size)` + `runtime.paint(painter)` directly,
//!   bypassing `Runtime::tick` entirely.
//!
//! - **H_FPSPANE_FILTER**: `FpsPane::frame_durations` requires both
//!   `SpanEnter` with `name == "frame"` AND a matching `SpanExit` with
//!   `duration_ns`. The `event!("frame::complete", ...)` emission in
//!   `Runtime::paint` is an Event, NOT a Span, so the filter discards
//!   it. Even if other spans named `frame::*` were present, only the
//!   literal name `"frame"` matches.
//!
//! - **H_BUFFER_CLEAR**: Some toggle path clears the subscriber ring
//!   between sample and paint. (Falsifiable by leaving the ring full
//!   of explicit `Event` records and asserting they survive
//!   `set_fps_overlay_enabled(true)`.)
//!
//! - **H_SHIM_DROP**: `DevToolsSubscriber`'s forwarding shim drops
//!   `SpanEnter`/`SpanExit` records and only forwards `Event` records.
//!   (Falsifiable by emitting a span directly and checking the ring.)
//!
//! - **H_CAPACITY_EVICTION**: The ring is so small that even if frame
//!   spans WERE emitted, they would be evicted before the overlay
//!   paint reads them. (Falsifiable: `DevToolsSubscriber::DEFAULT_CAPACITY`
//!   is 10_000, far larger than the 60-frame history the overlay
//!   needs.)
//!
//! # Discipline
//!
//! - All tests are mechanism-witnesses pinning the data-flow shape.
//! - No production code is modified by these tests.
//! - Production-shape paths preferred — `openapp_widget::WidgetApp::draw` is invoked
//!   the same way `OpenAppHandler::draw` invokes it in the binary.

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_devtools_with, panes::FpsPane, DevToolsConfig, DevToolsSubscriber, TraceFilter,
};
use openapp_trace::{Subscriber, Trace, TraceKind};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── H_PRODUCER_MISSING: literal grep-style witness ─────────────────
//
// Read the production runtime + app source files and assert that NO
// production code path opens a `span_enter!("frame", ...)`. This is a
// static-source witness — it pins the absence of the producer in the
// production path without relying on runtime behavior.
//
// We allow exactly two emitters under feature gates that are NOT
// active in production:
//   - `Runtime::tick` (runtime.rs:6390) — test-only convenience; no
//     production callers (verified by H_PRODUCER_NO_CALLERS below).
//   - `run_synthetic` (run_synthetic.rs:219) — gated under
//     `cfg(feature = "__test-support")`; not active in counter binary.

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_PRODUCER_WIRED (post-P4.2.0c) — production paint path (openapp_widget::WidgetApp::draw) routes through Runtime::tick which opens `span_enter!("frame", "frame_no" => N)`; equivalently, openapp_widget::WidgetApp::draw's body now contains a `runtime.tick(` call site that delegates the per-window frame to the canonical producer. Source-text witness for the architectural fix.
#[test]
fn ap15_producer_wired_widgetapp_draw_routes_through_runtime_tick_post_p4_2_0c() {
    // Source-text scan: grep openapp_widget::WidgetApp::draw's body for `runtime.tick(`
    // — the delegation site that brings the canonical `frame` span
    // producer into the production paint path. Pre-P4.2.0c: zero
    // matches. Post-P4.2.0c: one match.
    let app_rs = include_str!("../../../openapp-widget/src/app.rs");
    let draw_fn_start = app_rs
        .find("fn draw(&mut self, window: WindowId")
        .expect("openapp_widget::WidgetApp::draw signature must exist post-P4.2.0c");
    // Bound the scan by the next trait method, not an arbitrary byte budget.
    // draw grew beyond 8 KB while retaining its runtime.tick delegation.
    let draw_tail = &app_rs[draw_fn_start..];
    let draw_end = draw_tail.find("\n    fn ").expect("next App method");
    let draw_window = &draw_tail[..draw_end];
    let delegates_to_tick = draw_window.contains("runtime.tick(");
    assert!(
        delegates_to_tick,
        "[AP#15 H_PRODUCER_WIRED post-P4.2.0c] openapp_widget::WidgetApp::draw MUST delegate the per-window \
         frame to `runtime.tick(...)` so the canonical `span_enter!(\"frame\", \"frame_no\" => N)` \
         producer fires on every production paint. Pre-P4.2.0c this site called \
         `runtime.flush_signals/layout/paint` directly, bypassing the frame-span emitter; \
         FpsOverlay::bars was always empty as a result."
    );
}

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_PRODUCER_HAS_PRODUCTION_CALLER (post-P4.2.0c) — Runtime::tick (the canonical emitter of `span_enter!("frame", ...)`) now has exactly ONE production caller: openapp_widget::WidgetApp::draw. The platform layer (openapp-platform/src/app.rs) remains a pure pass-through (OpenAppHandler::draw calls app.draw, not runtime.tick directly) so the architectural seam (App trait) stays clean.
#[test]
fn ap15_producer_has_production_caller_widgetapp_draw_post_p4_2_0c() {
    // Source-text scan: openapp_widget::WidgetApp::draw (the production `App::draw`
    // impl) MUST call `runtime.tick(...)`. The platform layer
    // (openapp-platform/src/app.rs) MUST NOT — it routes through the
    // `App` trait boundary unchanged.
    let app_rs = include_str!("../../../openapp-widget/src/app.rs");
    let platform_app_rs = include_str!("../../../openapp-platform/src/app.rs");

    assert!(
        app_rs.contains("runtime.tick("),
        "[AP#15 H_PRODUCER_HAS_PRODUCTION_CALLER post-P4.2.0c] WidgetApp \
         (openapp-widget/src/app.rs) MUST call `runtime.tick(...)` — that delegation \
         is the architectural fix that wires the canonical `frame` span producer into \
         the production paint path."
    );
    assert!(
        !platform_app_rs.contains("runtime.tick(")
            && !platform_app_rs.contains("self.runtime.tick("),
        "[AP#15 architectural seam] openapp-platform/src/app.rs MUST NOT call \
         runtime.tick(...) directly — the platform layer routes through the App trait \
         (app.draw / app.on_event) and stays widget-runtime-agnostic. The runtime.tick \
         delegation lives in openapp_widget::WidgetApp::draw (the App impl)."
    );
}

// ─── H_FPSPANE_FILTER: live ring + filter check ─────────────────────

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_FPSPANE_FILTER — FpsPane::frame_durations is bound to records with `name=="frame"` + kind==SpanEnter (and matching SpanExit with duration_ns). It does NOT match `frame::complete` Events nor any other name. Verified by emitting a `frame::complete` Event with a unique sentinel duration field and asserting NO bar in the FpsPane output reflects that sentinel.
#[test]
fn ap15_h_fpspane_filter_excludes_frame_complete_event() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let handle = openapp_devtools::current_subscriber_handle()
            .expect("install_devtools must register the shared subscriber");

        // Pre-emit-bars snapshot — other tests' state may have
        // seeded `frame` SpanEnter pairs into the ring; that's fine,
        // we measure the DELTA after emitting `frame::complete`-only
        // events.
        let pre_bars = openapp_devtools::with_current_subscriber(|sub| {
            FpsPane { history_len: 60 }.frame_durations(sub).len()
        })
        .unwrap_or(0);

        // Emit ONLY a `frame::complete` Event (the kind production
        // actually emits per `runtime.rs:5749`). This is the most
        // optimistic case for the consumer — if FpsPane interpreted
        // `frame::complete` as a frame-duration record, this would
        // increase the bar count by 120.
        {
            let mut guard = handle.lock().expect("mutex");
            let fields: [openapp_trace::Field<'_>; 1] =
                [("non_blank_pixel_ratio", openapp_trace::FieldValue::F64(0.5))];
            for i in 0u64..120 {
                guard.on_trace(Trace::Event {
                    name: "frame::complete",
                    parent: None,
                    fields: &fields,
                    wall_time_ns: 999_000_000_000 + i * 16_666_666,
                });
            }
        }

        let post_bars = openapp_devtools::with_current_subscriber(|sub| {
            FpsPane { history_len: 60 }.frame_durations(sub).len()
        })
        .unwrap_or(0);

        // The bar count MUST be ≤ pre_bars (frame::complete events
        // contribute zero to the pane's filter). If post_bars > pre_bars,
        // FpsPane is wrongly counting these events as frame durations.
        assert!(
            post_bars <= pre_bars,
            "[AP#15 H_FPSPANE_FILTER] FpsPane MUST NOT count `frame::complete` Events as \
             frame durations — filter requires SpanEnter+SpanExit pair with name==\"frame\". \
             pre_bars={pre_bars}, post_bars={post_bars} (120 frame::complete events emitted in between)."
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_FPSPANE_FILTER positive case — when explicit `frame` SpanEnter+SpanExit pairs ARE in the ring (the shape Runtime::tick emits), FpsPane DOES materialize bars. Falsifies the "filter is fundamentally broken" alternative and pins the producer-shape as the sole gap.
#[test]
fn ap15_h_fpspane_filter_accepts_explicit_frame_spans() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let handle = openapp_devtools::current_subscriber_handle()
            .expect("install_devtools must register the shared subscriber");

        // Manually emit 60 SpanEnter/SpanExit pairs with name=="frame"
        // — the EXACT shape Runtime::tick produces. The handle is
        // shared with the production trace pipeline so this proves
        // the FpsPane consumer side works given correct producer
        // shape.
        {
            let mut guard = handle.lock().expect("mutex");
            let fields: [openapp_trace::Field<'_>; 0] = [];
            for i in 0u64..60 {
                // Each frame uses a unique SpanId via the canonical
                // openapp-trace __test-support allocator (the
                // `NonZeroU64` constructor is crate-private).
                let _ = i; // silence unused-iter-var warning
                let id = openapp_trace::__alloc_span_id();
                let wall_enter = i * 16_666_666;
                let wall_exit = wall_enter + 16_000_000; // 16ms frame
                guard.on_trace(Trace::SpanEnter {
                    id,
                    parent: None,
                    name: "frame",
                    fields: &fields,
                    wall_time_ns: wall_enter,
                });
                guard.on_trace(Trace::SpanExit {
                    id,
                    duration_ns: wall_exit - wall_enter,
                });
            }
        }

        let bars: Vec<u64> = openapp_devtools::with_current_subscriber(|sub| {
            let pane = FpsPane { history_len: 60 };
            pane.frame_durations(sub)
                .iter()
                .map(|d| d.duration_ns)
                .collect()
        })
        .unwrap_or_default();

        assert_eq!(
            bars.len(),
            60,
            "[AP#15 H_FPSPANE_FILTER positive] FpsPane MUST materialize 60 bars when \
             60 explicit `frame` SpanEnter+SpanExit pairs are present in the ring. \
             Got {} bars; expected 60. This isolates the gap to the producer side \
             (no one in production opens a `frame` span).",
            bars.len()
        );
        assert!(
            bars.iter().all(|d| *d == 16_000_000),
            "[AP#15 H_FPSPANE_FILTER positive] each bar must be 16ms (the duration we emitted)"
        );
    });
}

// ─── H_BUFFER_CLEAR: toggle does not nuke the ring ──────────────────

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_BUFFER_CLEAR (falsified) — set_fps_overlay_enabled(true) does NOT clear the DevToolsSubscriber ring; pre-existing records survive the toggle. Removes the "ring is cleared on toggle" hypothesis from the search space.
#[test]
fn ap15_h_buffer_clear_toggle_preserves_ring() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let handle = openapp_devtools::current_subscriber_handle()
            .expect("install_devtools must register the shared subscriber");

        // Seed the ring with 30 generic events.
        {
            let mut guard = handle.lock().expect("mutex");
            for i in 0u64..30 {
                let fields: [openapp_trace::Field<'_>; 0] = [];
                guard.on_trace(Trace::Event {
                    name: "test::seed",
                    parent: None,
                    fields: &fields,
                    wall_time_ns: i,
                });
            }
        }
        let pre = openapp_devtools::current_subscriber_len();

        // Toggle on, then off.
        openapp_devtools::set_fps_overlay_enabled(true);
        let mid = openapp_devtools::current_subscriber_len();
        openapp_devtools::set_fps_overlay_enabled(false);
        let post = openapp_devtools::current_subscriber_len();

        assert!(
            mid >= pre,
            "[AP#15 H_BUFFER_CLEAR] toggle ON cleared the ring: pre={pre}, mid={mid}"
        );
        assert!(
            post >= mid,
            "[AP#15 H_BUFFER_CLEAR] toggle OFF cleared the ring: mid={mid}, post={post}"
        );
    });
}

// ─── H_SHIM_DROP: forwarding shim preserves spans ───────────────────

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_SHIM_DROP (falsified) — DevToolsSubscriber's ForwardingShim forwards SpanEnter/SpanExit records into the ring unchanged. Removes the "shim drops spans" hypothesis from the search space.
#[test]
fn ap15_h_shim_drop_forwards_spans_unchanged() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        let handle = openapp_devtools::current_subscriber_handle()
            .expect("install_devtools must register the shared subscriber");

        let pre = openapp_devtools::current_subscriber_len();
        {
            let mut guard = handle.lock().expect("mutex");
            let id = openapp_trace::__alloc_span_id();
            let fields: [openapp_trace::Field<'_>; 0] = [];
            guard.on_trace(Trace::SpanEnter {
                id,
                parent: None,
                name: "test::shim-witness",
                fields: &fields,
                wall_time_ns: 1,
            });
            guard.on_trace(Trace::SpanExit {
                id,
                duration_ns: 100,
            });
        }
        let post = openapp_devtools::current_subscriber_len();

        assert_eq!(
            post - pre,
            2,
            "[AP#15 H_SHIM_DROP] expected SpanEnter + SpanExit (2 records) to land in ring; \
             got delta={}",
            post - pre
        );

        // Confirm we can find the SpanEnter back by name. The
        // SpanExit record stores name = "" per
        // `subscriber.rs:trace_to_owned_record` (the Trace::SpanExit
        // variant carries only `id` + `duration_ns` — no name). So
        // ByName matches the Enter only, while OfKind(SpanExit)
        // matches the Exit.
        let enter_count = openapp_devtools::with_current_subscriber(|sub| {
            sub.query(TraceFilter::ByName("test::shim-witness")).count()
        })
        .unwrap_or(0);
        assert_eq!(
            enter_count, 1,
            "[AP#15 H_SHIM_DROP] expected ByName filter to find the SpanEnter (name carried); got {enter_count}"
        );
    });
}

// ─── H_CAPACITY_EVICTION: default ring is large enough ──────────────

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_CAPACITY_EVICTION (falsified) — DevToolsSubscriber::DEFAULT_CAPACITY is 10_000, dwarfing the 60-frame history FpsPane requests. Removes the "ring evicts the 60 frame records before paint reads them" hypothesis.
#[test]
fn ap15_h_capacity_eviction_default_ring_holds_60_frames() {
    let cap = DevToolsSubscriber::DEFAULT_CAPACITY;
    // 60 frames × 2 records (Enter + Exit) = 120 records minimum.
    // The ring also accumulates layout/paint/dispatch spans (≈ 20+
    // per frame in counter-shape apps). Even at 100 records/frame the
    // 10_000-cap ring holds 100 frames before eviction starts — well
    // above the 60-frame history requirement.
    assert!(
        cap >= 120,
        "[AP#15 H_CAPACITY_EVICTION] default capacity {cap} can't hold 60 frame spans"
    );
}

// ─── H_PRODUCTION_OBSERVED: end-to-end witness via openapp_widget::WidgetApp::draw ──

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_PRODUCTION_OBSERVED (post-P4.2.0c) — drive 10 production-shape openapp_widget::WidgetApp::draw cycles (via HeadlessHarness::tick which is binary-identical to OpenAppHandler::draw on the App::draw call); assert ≥10 `frame` SpanEnter records appear in the ring. Post-P4.2.0c the production paint path routes through Runtime::tick which opens span_enter!("frame", "frame_no" => N) once per frame.
#[test]
fn ap15_production_widgetapp_draw_emits_frame_spans_post_p4_2_0c() {
    use openapp_devtools::DevToolsRoot;
    use openapp_platform::headless::DEFAULT_SIZE;

    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let root = || {
            openapp_widget::WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let app = openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new(root));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // Warm-up frame; some first-frame paths emit one-time spans.
        let _ = harness.tick();

        // Count `frame` SpanEnter records before + after 10 ticks.
        let before = openapp_devtools::with_current_subscriber(|sub| {
            sub.query(TraceFilter::ByName("frame"))
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .count()
        })
        .unwrap_or(0);

        const TICKS: usize = 10;
        for _ in 0..TICKS {
            let _ = harness.tick();
        }

        let after = openapp_devtools::with_current_subscriber(|sub| {
            sub.query(TraceFilter::ByName("frame"))
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .count()
        })
        .unwrap_or(0);

        let delta = after.saturating_sub(before);
        // ★ POST-P4.2.0c CANONICAL WITNESS ★
        //
        // Pre-fix HEAD: delta == 0 — the production openapp_widget::WidgetApp::draw
        // path emitted ZERO `frame` SpanEnter records (the original
        // root cause of `FpsOverlay::bars` being empty).
        //
        // Post-P4.2.0c: openapp_widget::WidgetApp::draw routes through Runtime::tick,
        // which opens `span_enter!("frame", "frame_no" => N)` once per
        // frame. Expect delta ≥ TICKS (one frame span per draw).
        assert!(
            delta >= TICKS,
            "[AP#15 H_PRODUCTION_OBSERVED post-P4.2.0c] expected ≥ {TICKS} `frame` SpanEnter \
             records emitted by {TICKS} production-shape openapp_widget::WidgetApp::draw cycles; got delta={delta}. \
             Post-P4.2.0c openapp_widget::WidgetApp::draw routes through Runtime::tick which opens the canonical \
             `frame` span around each per-window frame cycle."
        );
    });
}

// ─── H_FPSOVERLAY_BARS_EMPTY: direct end-to-end consumer witness ────

// SEAM-TEST-TAXONOMY: cell=ap15-pipeline; kind=mechanism-witness; mechanism=H_FPSOVERLAY_BARS_POPULATED (post-P4.2.0c) — after N production-shape openapp_widget::WidgetApp::draw cycles, the count of `frame` SpanEnter records in the ring (which is exactly what FpsOverlay::bars reads via FpsPane::frame_durations) grows by ≥N. User-observable layer: FpsOverlay::paint reads bars at overlays.rs:393-394 and now has data to render.
#[test]
fn ap15_fpsoverlay_bars_populated_after_production_draws_post_p4_2_0c() {
    use openapp_devtools::DevToolsRoot;
    use openapp_platform::headless::DEFAULT_SIZE;

    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let root = || {
            openapp_widget::WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        };
        let app = openapp_devtools::in_instrument_palette(openapp_widget::WidgetApp::new(root));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = harness.tick(); // warmup

        // Delta-shape: count `frame` SpanEnter records before + after
        // 10 production-shape draws. Test-isolation safe — does not
        // depend on absolute counts (other tests may have seeded
        // explicit `frame` spans into the shared subscriber ring).
        let before_frame_enters = openapp_devtools::with_current_subscriber(|sub| {
            sub.query(TraceFilter::ByName("frame"))
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .count()
        })
        .unwrap_or(0);

        const TICKS: usize = 10;
        for _ in 0..TICKS {
            let _ = harness.tick();
        }

        let after_frame_enters = openapp_devtools::with_current_subscriber(|sub| {
            sub.query(TraceFilter::ByName("frame"))
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .count()
        })
        .unwrap_or(0);

        let delta = after_frame_enters.saturating_sub(before_frame_enters);

        assert!(
            delta >= TICKS,
            "[AP#15 H_FPSOVERLAY_BARS_POPULATED post-P4.2.0c] ★ USER-OBSERVABLE WITNESS ★ \
             {TICKS} production-shape openapp_widget::WidgetApp::draw cycles added {delta} new `frame` SpanEnter \
             records to the ring (expected ≥ {TICKS}). These are the records FpsOverlay::bars \
             reads (via FpsPane::frame_durations); post-P4.2.0c the production paint path opens \
             a `frame` span per draw via Runtime::tick, so the consumer side now has data and \
             FpsOverlay::paint commits pixels."
        );
    });
}
