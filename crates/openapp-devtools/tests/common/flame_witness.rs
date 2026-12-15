//! **P4.4.0 — Production-shape pixel/structure-witness harness.**
//!
//! This module is the **pixel-witness BINDING infrastructure** for
//! Phase 4.4 (ARCH §15.5 Frame Flame Graph delivery). It closes finding
//! **F10**: every prior flame-graph data test fed *synthesized* records
//! into a bare collector and asserted on `collect()` return values —
//! never driving the real producer, never asserting the rendered output.
//! That is why a broken depth-stacking renderer shipped green.
//!
//! The harness here drives a **production-shape** frame
//! (`install_devtools` → `WidgetApp::draw` → `Runtime::tick`, **never**
//! `HeadlessHarness::open_secondary_window`) so the canonical `frame` /
//! `layout::commit` / `widget::paint` spans land in the live
//! `DevToolsSubscriber` ring, then paints `FrameFlameGraphPane` *through
//! that same ring* and reads back **rendered structure + pixels** (bar
//! depth, rect geometry, reference-line present/absent + color).
//!
//! # Harness home — decision (1a)
//!
//! Per the card's Step 1, the harness lives in
//! `crates/openapp-devtools/tests/common/` next to the established
//! [`super::on_main`] singleton-worker helper (`common/mod.rs:53`) and is
//! re-exported from `common/mod.rs`. This keeps the harness with its only
//! consumers (the devtools tests) and reuses the already-working
//! singleton-worker pattern. We did **not** widen the production surface
//! (option 1b) because no second test binary or crate needs the harness
//! at HEAD.
//!
//! # Zero production blast radius — decision
//!
//! Both Step-4b seams ([`tick_with_events`](FlameWitnessHarness::tick_with_events),
//! Seam A; and [`tick_with_injected_frame_duration`](FlameWitnessHarness::tick_with_injected_frame_duration),
//! Seam B) are implemented **entirely in test code** over the *existing
//! public* surface — `HeadlessHarness::app_mut`,
//! `WidgetApp::runtime_mut`, `Runtime::tick`, and the live shared
//! subscriber handle. **No production `src/` is touched** (AC 7 holds in
//! full — including the B2 escape valve, which we did NOT need). See the
//! per-seam rustdoc for the exact routing.
//!
//! # The `install_devtools`-vs-`install_subscriber` pitfall (Risk 2)
//!
//! The harness installs the subscriber via
//! [`install_devtools`](openapp_devtools::install_devtools) ONLY. That
//! path routes through `install_shared_subscriber`
//! (`subscriber.rs:220`), which sets BOTH the trace slot AND
//! `SHARED_SUBSCRIBER` (`subscriber.rs:206`) — so the pane's
//! `with_current_subscriber` read (`subscriber.rs:315`) sees the SAME
//! ring the driven frame wrote to. The sibling `install_subscriber`
//! (`window.rs:398`) sets the trace slot but NOT `SHARED_SUBSCRIBER`, so
//! a pane painted after it would read the wrong/empty ring and render
//! the "(no frames captured yet)" hint. NEVER use `install_subscriber`
//! here. The `harness_renders_data_bearing_bars_not_empty_hint` +
//! `non_background_pixels_in_viz` self-test catches a mis-wire (it would
//! render only the empty hint and fail).
//!
//! # Mount shape (4a) + the in-flight-frame fact (per-maker decision)
//!
//! The pane-render harness's App root **IS** the [`FrameFlameGraphPane`]
//! painted across the full surface (mount shape 4a — one `WidgetApp`, one
//! real `Runtime::tick`, one runtime-built `PaintCtx`; never the rejected
//! hand-built `PaintCtx::new` of `v23_p4_27b`). The key empirical fact a
//! maker MUST understand: because the pane paints *inside* its own
//! `Runtime::tick` frame span, the **most-recent `frame` SpanEnter at paint
//! time is the in-flight one (its `SpanExit` has not landed →
//! `duration_ns = 0` → a degenerate ~1px bar)**. The card's `frame_window
//! = 1` recommendation assumed the rendered frame would be complete; it is
//! not when the pane is the frame producer. **Resolution (documented
//! deviation): use `frame_window = 2`** so `collect` returns the
//! most-recent COMPLETED frame (wide bars — produced by THIS harness, so
//! deterministic per the card's Step-4 determinism note) PLUS the in-flight
//! sliver, and scope the depth measurement to the WIDE band via the
//! [`MIN_BAR_RUN_PX`] width filter (the pixel-space equivalent of the
//! card's permitted "scan depth within a single frame's sub-region"). The
//! 1px in-flight sliver is filtered out; the depth axis of the one real
//! completed frame is what [`FlameWitnessHarness::count_distinct_bar_rows`]
//! measures.
//!
//! # Delta-shape ring counting (Risk 1 / AC 6)
//!
//! `install_devtools` is an `OnceLock` (first-write-wins); the ring then
//! accumulates across every test in the binary. The **producer-half**
//! ring witness therefore counts the `frame` SpanEnter **delta**
//! (before/after the drive), never an absolute count — matching the
//! `ap15_…:451-454` discipline. The **rendered** row-count witness is NOT
//! made deterministic by delta-shape (the pane reads the *absolute* last
//! `frame_window` frames through `collect`, `panes.rs:84-90`); it is made
//! deterministic instead by the `frame_window = 2` + wide-band scoping
//! above AND by the painting harness being the producer of the completed
//! frame it renders (the pane-as-root mount produces a `frame` per `tick`).
//!
//! # fork-agnosticism (for P4.4.3)
//!
//! The structure + ring helpers assert the rendered/ring *result*, never
//! the producer *mechanism*. [`count_distinct_bar_rows`](FlameWitnessHarness::count_distinct_bar_rows)
//! asserts "an inner bar appears at depth ≥ N within one frame"; the
//! ring accessor asserts "a `signal::set` / `widget::paint` is reachable
//! as a descendant of the live `frame`". Whichever fork P4.4.3 ships
//! (Fork A: child spans, or Fork B: synthetic-parenting-of-Events), the
//! same witness verifies it — the helpers cannot accidentally couple to
//! one fork.

#![allow(dead_code)]

use openapp_devtools::{
    install_devtools_with, with_current_subscriber, DevToolsConfig, DevToolsRoot,
    FrameFlameGraphPane,
};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{App, UiEvent, WindowId};
use openapp_trace::{SpanId, Subscriber, TraceKind, TraceRecord};
use openapp_widget::WidgetApp;

// ─── Tolerances (Risk 4 — pixel-readback determinism) ───────────────────
//
// Skia premul/RGBA8888 readback yields ±1/channel and antialiased bar
// edges blur the row-band scan. We use tolerance-banded non-background
// detection (the P4.2.0c precedent's 8..16 band) + run-length thresholds,
// never exact color equality.

/// Per-channel tolerance for "is this pixel the pane background?" tests.
/// Matches the P4.2.0c `tolerance = 8..16` precedent.
pub const BG_TOLERANCE: u8 = 12;

/// The DevTools chrome fallback background under `root_default`
/// (`chrome_fallback::DEVTOOLS_FALLBACK_BG` = `#333336`). The pane fills
/// its bounds with this when the theme background is transparent (the
/// default headless theme). Bars + reference line paint *over* it in
/// lighter / red colors, so non-background detection against this value
/// is the cleanest discrimination.
pub const PANE_FALLBACK_BG: [u8; 4] = [0x33, 0x33, 0x36, 0xFF];

/// A scanline must carry a contiguous non-background (non-red) horizontal
/// run of at least this many physical pixels to count as a **bar-bearing**
/// scanline for depth-row detection. This is the load-bearing filter that
/// separates a COMPLETED frame's wide bars (hundreds of px) from the
/// IN-FLIGHT frame's degenerate ~1px sliver (a frame whose `SpanExit` has
/// not yet landed renders `duration_ns = 0` → `bar_w = 0.5`, see
/// `flame_graph.rs:383`). The completed frame the harness reads is the one
/// whose depth we measure; the in-flight sliver is filtered out. 24px is
/// comfortably below the ~600px a real ~15ms frame bar spans yet far above
/// any 1px in-flight sliver or antialias speck.
const MIN_BAR_RUN_PX: u32 = 24;

/// A reference-line column must have at least this fraction of its scanned
/// height be near-red for [`FlameWitnessHarness::vertical_line_present_at`]
/// to report the line present.
const REF_LINE_MIN_COVERAGE: f32 = 0.30;

/// Header chrome strip height in the pane layout (`flame_graph.rs`:
/// `PADDING (12) + HEADER_HEIGHT (24) + MODE_BAR_HEIGHT (22)` above the viz
/// region). Used to scope structure scans to the viz region below the header.
///
/// **P4.7.14b lockstep (BINDING).** The mode-selector "mode bar" added a
/// SECOND header row of height `MODE_BAR_HEIGHT = 22.0`, so the viz origin
/// shifts down by that amount. This const MUST stay in EXACT agreement with
/// the paint pass's `viz_origin_y = bounds.y + PADDING + HEADER_HEIGHT +
/// MODE_BAR_HEIGHT` (`flame_graph_paint.rs`); a mismatch silently breaks the
/// W2/W3 viz-fraction math.
pub const VIZ_TOP_OFFSET_LOGICAL: f32 = 12.0 + 24.0 + 22.0;

/// Inner padding the pane reserves on each edge (`flame_graph.rs:PADDING`).
pub const VIZ_PADDING_LOGICAL: f32 = 12.0;

// ─── Producing roots ────────────────────────────────────────────────────

/// Construct a producing-root harness — root is [`DevToolsRoot`], which
/// lays out a non-trivial widget subtree so `layout::commit` /
/// `widget::paint` inner bars exist under `frame`. This is the
/// **producer-half** driver (Step 2). The subscriber is installed via
/// [`install_devtools`] (the mandatory shared-ring path).
///
/// Must run inside [`super::on_main`] (the `SignalRuntime::assert_main_thread`
/// contract — `WidgetApp::new` constructs a `Runtime`).
#[must_use]
pub fn new_producer_harness() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    }));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Construct a pane-render harness whose App **root IS the
/// [`FrameFlameGraphPane`]** painted across the full surface — mount
/// shape **(4a-flavored same-app produce-then-paint)**.
///
/// # Mount-shape decision (4a)
///
/// The card offers (4a) same-app-mount and (4b) two-phase. We use a
/// **single harness whose root is the pane**: each [`HeadlessHarness::tick`]
/// (a) opens a `frame` span and lays-out + paints the pane, emitting the
/// pane's own `layout::commit` / `widget::paint` under that `frame`, and
/// (b) the pane's paint body reads the live ring via
/// `with_current_subscriber` → `FrameFlameGraph::collect`. So **one
/// `WidgetApp`, one real `Runtime::tick`, one runtime-built `PaintCtx`**
/// (NOT a hand-built `PaintCtx::new` — the rejected `v23_p4_27b` shape).
/// This is the highest-fidelity option and, crucially, the painting
/// harness is itself the producer of the completed frame the pane renders.
///
/// # `frame_window` — pass **2** for rendered witnesses (per-maker)
///
/// The card recommends `frame_window = 1`. But because the pane paints
/// *inside* its own `Runtime::tick` frame span, the most-recent `frame`
/// SpanEnter at paint time is the IN-FLIGHT one (duration 0 → a degenerate
/// ~1px bar). To render a WIDE, completed frame, callers pass
/// `frame_window = 2` (and drive ≥3 ticks): `collect` then returns the
/// most-recent COMPLETED frame (wide, produced by THIS harness) PLUS the
/// in-flight sliver, and [`FlameWitnessHarness::count_distinct_bar_rows`]'
/// width filter ([`MIN_BAR_RUN_PX`]) scopes the depth measurement to the
/// completed frame (discarding the sliver) — the pixel-space form of the
/// card's permitted "scan depth within a single frame's sub-region". See
/// the module rustdoc's "in-flight-frame fact" section.
///
/// Must run inside [`super::on_main`].
#[must_use]
pub fn new_pane_harness(frame_window: usize) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let mut pane = FrameFlameGraphPane::new();
    pane.frame_window = frame_window;
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

/// Draw the inspector against the real records already produced by this harness.
/// The real DevTools window suppresses its entire frame; an ordinary MAIN pane
/// fixture must explicitly enter that same scope. This does not freeze the ring
/// or the reactive geometry, and subsequent producer ticks still advance it.
pub fn draw_inspector_frame(harness: &mut HeadlessHarness<WidgetApp>) {
    let before = RingSnapshot::take()
        .expect("installed trace subscriber")
        .frame_enter_count;
    {
        let _inspector = openapp_trace::DevToolsScopeGuard::new();
        assert!(harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("pane runtime")
            .mark_root_paint_dirty_window_scoped());
        let _ = harness.tick();
    }
    assert_eq!(
        RingSnapshot::take()
            .expect("installed trace subscriber")
            .frame_enter_count,
        before,
        "the inspector draw must not manufacture another inspected frame"
    );
}

/// w5-207 perturbation: delay one real frame inside its measured span.
/// This is host load, not an advance of the harness's synthetic clock.
pub fn stall_next_frame() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    struct Empty;
    impl Subscriber for Empty {
        fn on_trace(&mut self, _: openapp_trace::Trace<'_>) {}
    }
    struct Stall {
        prior: Option<Box<dyn Subscriber + Send>>,
        fired: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }
    impl Subscriber for Stall {
        fn on_trace(&mut self, trace: openapp_trace::Trace<'_>) {
            if matches!(
                &trace,
                openapp_trace::Trace::SpanEnter { name: "frame", .. }
            ) && !self.fired.swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            if let Some(prior) = &mut self.prior {
                prior.on_trace(trace);
            }
        }
    }
    let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let prior = openapp_trace::set_subscriber(Box::new(Empty));
    drop(openapp_trace::set_subscriber(Box::new(Stall {
        prior,
        fired: fired.clone(),
    })));
    fired
}

// ─── Ring-snapshot accessor (Step 3) ────────────────────────────────────

/// An owned snapshot of the live ring's `frame`-span structure, taken via
/// [`with_current_subscriber`] so assertions run *after* the lock
/// releases (the §15.5 no-feedback-loop / no-deadlock shape). Cloning
/// what we keep keeps the mutex held only for the snapshot duration.
#[derive(Debug, Clone)]
pub struct RingSnapshot {
    /// Count of `frame` SpanEnter records currently in the ring. Use
    /// [`Self::frame_enter_delta`] against a prior snapshot — never the
    /// absolute value (Risk 1 / AC 6).
    pub frame_enter_count: usize,
    /// The `SpanId` of the most-recent `frame` SpanEnter, if any.
    pub most_recent_frame_id: Option<SpanId>,
    /// Owned `(id, parent, name)` triples for every `SpanEnter` in the
    /// ring, in FIFO order. Sufficient to walk parent chains the same way
    /// `collect` does (`panes.rs:96-126`).
    pub span_enters: Vec<(SpanId, Option<SpanId>, String)>,
}

impl RingSnapshot {
    /// Take a snapshot of the live shared ring. Returns `None` if no
    /// subscriber is installed.
    #[must_use]
    pub fn take() -> Option<Self> {
        with_current_subscriber(|sub| {
            let frame_enters: Vec<&TraceRecord> = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
                .collect();
            let frame_enter_count = frame_enters.len();
            let most_recent_frame_id = frame_enters.last().and_then(|r| r.id);
            let span_enters = sub
                .records()
                .filter(|r| r.kind == TraceKind::SpanEnter)
                .filter_map(|r| r.id.map(|id| (id, r.parent, r.name.clone())))
                .collect();
            RingSnapshot {
                frame_enter_count,
                most_recent_frame_id,
                span_enters,
            }
        })
    }

    /// Delta of `frame` SpanEnter records since `earlier` — the
    /// delta-shape primitive (AC 6). Saturating so a (shouldn't-happen)
    /// eviction never panics.
    #[must_use]
    pub fn frame_enter_delta(&self, earlier: &RingSnapshot) -> usize {
        self.frame_enter_count
            .saturating_sub(earlier.frame_enter_count)
    }

    /// True iff the most-recent `frame` span has at least one `name`
    /// descendant (any SpanEnter whose parent chain leads back to the
    /// most-recent `frame` id). Mirrors `collect`'s `in_frame` walk
    /// (`panes.rs:117-126`). Fork-agnostic: works for a `widget::paint`
    /// span (Fork-independent) as well as a `signal::set` span if P4.4.3
    /// ships Fork A.
    #[must_use]
    pub fn most_recent_frame_has_descendant_named(&self, name: &str) -> bool {
        let Some(frame_id) = self.most_recent_frame_id else {
            return false;
        };
        // Build id -> parent lookup over all SpanEnters.
        let parents: std::collections::HashMap<SpanId, Option<SpanId>> = self
            .span_enters
            .iter()
            .map(|(id, parent, _)| (*id, *parent))
            .collect();
        let leads_to_frame = |start: SpanId| -> bool {
            let mut cur = Some(start);
            while let Some(id) = cur {
                if id == frame_id {
                    return true;
                }
                cur = parents.get(&id).copied().flatten();
            }
            false
        };
        self.span_enters
            .iter()
            .filter(|(_, _, n)| n == name)
            .any(|(id, _, _)| leads_to_frame(*id))
    }
}

// ─── Seam A + Seam B + pixel/structure readback ─────────────────────────
//
// These are free functions over `&mut HeadlessHarness<WidgetApp>` so they
// use only the *existing public* harness/runtime surface — zero `src/`
// change (AC 7). They are grouped on an extension trait so call sites read
// `harness.tick_with_events(&evs)`.

/// Extension methods on the headless harness that this witness card owns.
/// Implemented over the public surface only (see module rustdoc).
pub trait FlameWitnessHarness {
    /// **Seam A — in-tick event drive.** Drive `events` through
    /// `Runtime::tick` so they hit the **step-1 event drain**
    /// (`runtime.rs:6313-6315`) INSIDE the open `frame` span
    /// (`runtime.rs:6275-6278`) — NOT through `HeadlessHarness::dispatch_event`'s
    /// `widget::handle` shim (`headless.rs:412-417`, which runs OUTSIDE
    /// any `frame` span).
    ///
    /// # Routing (no production change)
    ///
    /// `WidgetApp::draw` hardcodes `runtime.tick(&[], …)` (`app.rs:1445`)
    /// and is the only `App::draw` impl, so we cannot reach the in-tick
    /// drain via `App::draw` without changing production. Instead we reach
    /// the runtime directly via the existing public
    /// `WidgetApp::runtime_mut(WindowId::MAIN)` (`app.rs:1054`, plain
    /// `pub`), build a per-tick test painter exactly as
    /// `HeadlessHarness::tick` does, then call
    /// `runtime.tick(events, size, &mut painter)` (the same
    /// `Runtime::tick` `WidgetApp::draw` delegates to). The owner-level
    /// pre-work `WidgetApp::draw` does before `runtime.tick`
    /// (pending-body drain `app.rs:1359-1364`; cross-window peek-apply
    /// `app.rs:1373-1377`) is a **no-op for the single-window harness
    /// root** (the body was inserted at `WidgetApp::new`; there is exactly
    /// one runtime), so skipping it is benign — confirmed in the impl doc.
    ///
    /// The events land via the production step-1 drain, so they yield the
    /// **production** `event::dispatch` SpanEnter (`dispatch.rs:135`) and
    /// any in-tick `signal::set`, all nested under the live `frame` span —
    /// NOT the `dispatch_event` shim.
    ///
    /// NEVER routes through `open_secondary_window` and NEVER hand-builds a
    /// `PaintCtx`.
    fn tick_with_events(&mut self, events: &[UiEvent]);

    /// **Seam B — deterministic frame-duration injection.** Drive ONE
    /// production-shape frame, then make the most-recent `frame` span's
    /// *observed* `duration_ns` equal `dur_ns` for the pane read — by
    /// emitting a single SpanExit override for the **real** frame span id
    /// through the live shared ring.
    ///
    /// # Why this flows through the real `collect` + paint path
    ///
    /// `FrameFlameGraph::collect` builds `durations: HashMap<SpanId, u64>`
    /// from SpanExit records (`panes.rs:106-113`); a `HashMap` collected
    /// in FIFO ring order keeps the **last** value for a duplicate key. We
    /// emit a second `Trace::SpanExit { id: <real frame id>, duration_ns:
    /// dur_ns }` AFTER the real one, through the *live* shared subscriber
    /// (`current_subscriber_handle().lock().on_trace(...)`) — so `collect`
    /// reads `dur_ns` for the genuinely-produced frame span. The frame
    /// tree (the `frame` SpanEnter + its `widget::*` descendants) is fully
    /// REAL; we override only the duration the pane reads. This is NOT a
    /// fresh synthesized tree (the forbidden F10 collector-level shape) —
    /// it is the card's "emit the real frame then adjust only the
    /// most-recent-frame `SpanExit` duration the pane will read, still
    /// through the live ring" (Seam B form B1, test-only, AC 7 intact).
    ///
    /// Returns the real frame `SpanId` whose duration was overridden, or
    /// `None` if no `frame` span was produced / no subscriber installed.
    fn tick_with_injected_frame_duration(&mut self, dur_ns: u64) -> Option<SpanId>;

    /// w5-207: every judged frame advances only the harness clock. Its real
    /// frame span reads that clock's delta; host stalls cannot change it.
    fn tick_with_budget_duration(&mut self, duration: std::time::Duration) -> Option<SpanId>;

    /// Count distinct painted Y-bands (depth rows) of WIDE bar fill inside
    /// the pane's viz region, by scanning scanlines for a non-background
    /// horizontal run ≥ [`MIN_BAR_RUN_PX`].
    ///
    /// **This counts DEPTH-rows of ONE real completed frame, NOT frame-rows
    /// across frames.** The harness reads the most-recent COMPLETED frame
    /// (wide bars, produced by `new_pane_harness(2)` + produce-then-paint)
    /// plus its own in-flight frame (a 1px sliver the width filter
    /// discards). The pre-P4.4.1 renderer lays the completed frame's `frame` +
    /// `layout::commit` + `widget::paint` bars on a SINGLE wide Y-band
    /// (`flame_graph.rs:366-369` increments `current_row` only on a
    /// `"frame"`-named bar), so the depth measurement yields **1** at the
    /// pre-P4.4.1 baseline;
    /// a depth-stacked renderer (P4.4.1) yields **≥2**. This is the **bar
    /// depth ≥ N** primitive and the exact value P4.4.1 inverts. Because the
    /// width filter scopes to the wide completed frame (not the thin
    /// in-flight sliver), the flip measures DEPTH, not frame count.
    fn count_distinct_bar_rows(&mut self) -> usize;

    /// Count non-background (non-red) bar-fill pixels inside the pane's bar
    /// sub-region (viz minus the reference-line band) — the
    /// data-bearing-bars-not-empty-hint primitive (Test 2). The empty-hint
    /// path draws NEITHER bars NOR the reference line, so it yields only the
    /// hint text's handful of pixels; a data-bearing render yields ≫ that
    /// (a real frame bar spans ~600px × ROW_HEIGHT).
    fn non_background_pixels_in_viz(&mut self) -> u32;

    /// Bounding rect (in physical pixels) of the non-background (non-red)
    /// bar fill inside the bar sub-region, or `None` if there is no bar
    /// fill. For rect-geometry assertions (a bar's left edge, width
    /// proportional to duration). Excludes the reference line.
    fn bar_fill_bounds(&mut self) -> Option<(u32, u32, u32, u32)>;

    /// Rightmost logical-x of the WIDE completed-frame bar fill (the bar
    /// whose width is proportional to the frame's `duration_ns`), scanning
    /// the FULL viz width (so an over-budget bar extending PAST the
    /// reference line is measured truthfully) and excluding the reference
    /// line itself. `None` if no wide bar renders. Consumed by the Seam-B
    /// self-test: an injected >16.6ms duration pushes this edge PAST
    /// [`Self::reference_line_x_logical`]; an injected <16.6ms one keeps it
    /// short of it — proving the injected duration reached
    /// `FrameFlameGraph::collect` + the bar-width scaling through the real
    /// paint path.
    fn completed_frame_bar_right_edge_logical(&mut self) -> Option<f32>;

    /// **P4.7.13b** — the right edge (logical x) of the MOST-RECENT depth-0
    /// `frame` slot's painted bar, read from the pane's
    /// `painted_bars_detailed()` structure (`rect.origin.x + rect.width`), or
    /// `None` if no frame slot painted.
    ///
    /// On the horizontal flame chart the 60 frames sit side-by-side at distinct
    /// wall-time x-origins, so the FULL-viz-width pixel scan
    /// ([`Self::completed_frame_bar_right_edge_logical`]) returns the rightmost
    /// edge across ALL frames in the window — which need not be the frame whose
    /// duration was just injected. This accessor instead targets the SAME
    /// most-recent `frame` slot that [`Self::reference_line_x_logical`] reports
    /// the budget boundary for, so a Seam-B "the injected duration drives the
    /// bar width relative to ITS OWN budget line" assertion compares an edge and
    /// a boundary on the same frame — deterministic under the per-frame
    /// geometry. Reads the EXACT painted rect (the single source of truth the
    /// click hit-test also resolves against), so it is band-aid-immune.
    fn recent_frame_bar_right_edge_logical(&self) -> Option<f32>;

    /// **P4.7.13b** — the LEFT edge (logical x, `rect.origin.x`) of the
    /// most-recent NON-DEGENERATE depth-0 `frame` slot's painted bar (its
    /// `frame_origin_x` on the horizontal chart), or `None` if no such frame
    /// painted. Paired with [`Self::recent_frame_bar_right_edge_logical`] +
    /// [`Self::reference_line_x_logical`] so a test can express a
    /// scale-INVARIANT proportional-width assertion: the bar's extent as a
    /// FRACTION of its own budget span,
    /// `(right - left) / (budget_x - left) = duration / 16.6ms`, is
    /// deterministic even though the absolute `scale_x` (window-wall-time
    /// dependent) is not. Reads the EXACT painted rect — band-aid-immune.
    fn recent_frame_bar_left_edge_logical(&self) -> Option<f32>;

    /// Sample the column at logical-x `ref_x_logical` across the viz
    /// region; return `Some([r,g,b,a])` (the modal near-red color) if a
    /// near-vertical run of red, distinct from BOTH the pane background
    /// AND the lighter bar fills, covers at least [`REF_LINE_MIN_COVERAGE`]
    /// of the scanned height — else `None`. The **reference-line
    /// present/absent + color** primitive (P4.4.2's witness). At HEAD the
    /// line is unconditional (`flame_graph.rs:399-420`) so it is present
    /// regardless of duration; P4.4.2 makes the under-budget arm ABSENT.
    fn vertical_line_present_at(&mut self, ref_x_logical: f32) -> Option<[u8; 4]>;

    /// The logical x at which the pane draws (or would draw) its 16.6ms
    /// reference line for the most-recent frame, on the **P4.7.13b horizontal
    /// flame-chart geometry**.
    ///
    /// Pre-P4.7.13b the line was a single window-wide column at
    /// `viz_origin_x + viz_width * 0.95`. On the horizontal chart each frame
    /// owns its own wall-time slot, so the budget boundary is **per-frame**:
    /// production draws the red marker at `frame_origin_x + FRAME_BUDGET_NS ·
    /// scale_x` for every over-budget `frame` (`flame_graph.rs`, grep
    /// `budget_w`). This helper reads THAT exact x straight from the pane's
    /// single-source-of-truth accessor
    /// [`FrameFlameGraphPane::reference_line_x`], which the paint loop records
    /// for the most-recent depth-0 `frame` slot (whether or not the line draws
    /// — an under-budget frame's boundary x is still well-defined). So the probe
    /// samples the column where the line ACTUALLY paints, not a stale constant
    /// or a reconstruction that the viz-right clamp could distort. When the pane
    /// has painted no frame slot yet (an unticked harness) it falls back to the
    /// old window-wide `viz_origin_x + viz_width * 0.95` so callers probing an
    /// unpainted pane still get a defined column.
    fn reference_line_x_logical(&self) -> f32;
}

impl FlameWitnessHarness for HeadlessHarness<WidgetApp> {
    fn tick_with_events(&mut self, events: &[UiEvent]) {
        let size = self.size();
        // Build a throwaway raster surface + test painter. Seam A asserts
        // only RING contents (not pixels), so a fresh per-call surface is
        // fine — it routes the SAME `Runtime::tick(events, …)` the
        // production `WidgetApp::draw` delegates to, with a real painter.
        let (w, h) = self.physical_size();
        let info = skia_safe::ImageInfo::new_n32_premul((w as i32, h as i32), None);
        let surface = skia_safe::surfaces::raster(&info, None, None)
            .expect("flame_witness: tick_with_events raster surface alloc");
        let mut painter = openapp_paint::test_support::build_test_painter(surface);
        let window = self.window_id();
        let runtime = self
            .app_mut()
            .runtime_mut(window)
            .expect("flame_witness: the harness's actual window runtime exists");
        runtime.tick(events, size, &mut painter);
        // Drain the painter (mirrors `HeadlessHarness::tick`'s drain) so
        // the surface is reclaimed cleanly; we discard it.
        let _ = openapp_paint::test_support::drain_test_painter(painter);
        // Mirror `tick`'s post-frame `about_to_wait` (drives animation +
        // future-wake scheduling); ignore the NextWake.
        let _ = self.app_mut().about_to_wait();
    }

    fn tick_with_injected_frame_duration(&mut self, dur_ns: u64) -> Option<SpanId> {
        // Drive ONE real production-shape frame.
        let _ = self.tick();
        // Find the real most-recent `frame` span id from the live ring.
        let frame_id = RingSnapshot::take()?.most_recent_frame_id?;
        // Emit a single SpanExit override for that REAL frame id, through
        // the LIVE shared subscriber. `collect`'s duration map keeps the
        // last SpanExit per id (FIFO order), so the pane reads `dur_ns`.
        let handle = openapp_devtools::current_subscriber_handle()?;
        {
            let mut guard = handle
                .lock()
                .expect("flame_witness: shared subscriber mutex poisoned");
            guard.on_trace(openapp_trace::Trace::SpanExit {
                id: frame_id,
                duration_ns: dur_ns,
            });
        }
        Some(frame_id)
    }

    fn tick_with_budget_duration(&mut self, duration: std::time::Duration) -> Option<SpanId> {
        let before = self.now();
        let _ = self.advance(duration);
        let elapsed = self.now().saturating_duration_since(before);
        let frame_id = RingSnapshot::take()?.most_recent_frame_id?;
        let handle = openapp_devtools::current_subscriber_handle()?;
        handle
            .lock()
            .expect("budget frame subscriber")
            .on_trace(openapp_trace::Trace::SpanExit {
                id: frame_id,
                duration_ns: u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX),
            });
        Some(frame_id)
    }

    fn count_distinct_bar_rows(&mut self) -> usize {
        let region = bar_scan_region_physical(self);
        let rows = detect_bar_rows(self, region);
        rows.len()
    }

    fn non_background_pixels_in_viz(&mut self) -> u32 {
        // Scan the BAR sub-region (viz minus the unconditional reference
        // line band) so this counts BAR fill, not the ref line. The
        // empty-hint path draws neither bars NOR the ref line, so a
        // data-bearing render yields ≫ the empty-hint text's handful of
        // pixels. We additionally exclude near-red so any ref-line
        // antialiasing that bleeds left does not inflate the count.
        let (x0, y0, x1, y1) = bar_scan_region_physical(self);
        let rgba = self.framebuffer_rgba();
        let (width, _) = self.physical_size();
        let row_bytes = (width as usize) * 4;
        let mut count = 0u32;
        for y in y0..y1 {
            for x in x0..x1 {
                let off = (y as usize) * row_bytes + (x as usize) * 4;
                let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                if pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE) && !is_near_red(px) {
                    count += 1;
                }
            }
        }
        count
    }

    fn bar_fill_bounds(&mut self) -> Option<(u32, u32, u32, u32)> {
        // Bar-scan region (ref line excluded) + non-red filter, so this is
        // the BAR geometry, not the reference line.
        let (x0, y0, x1, y1) = bar_scan_region_physical(self);
        let rgba = self.framebuffer_rgba();
        let (width, _) = self.physical_size();
        let row_bytes = (width as usize) * 4;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut any = false;
        for y in y0..y1 {
            for x in x0..x1 {
                let off = (y as usize) * row_bytes + (x as usize) * 4;
                let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                if pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE) && !is_near_red(px) {
                    any = true;
                    min_x = min_x.min(x);
                    min_y = min_y.min(y);
                    max_x = max_x.max(x);
                    max_y = max_y.max(y);
                }
            }
        }
        if any {
            Some((min_x, min_y, max_x + 1, max_y + 1))
        } else {
            None
        }
    }

    fn completed_frame_bar_right_edge_logical(&mut self) -> Option<f32> {
        // Find the WIDE completed-frame Y-band(s), then within those
        // scanlines take the rightmost non-bg, non-red pixel — scanning the
        // FULL viz width so an over-budget bar extending PAST the reference
        // line is measured truthfully. (The reference line itself is
        // near-red and excluded.)
        let bar_region = bar_scan_region_physical(self);
        let bands = detect_bar_rows(self, bar_region);
        let (_, band_y0, _, band_y1) = bar_region;
        // Use the union of detected wide bands; if none, no wide bar.
        let (wy0, wy1) = match (bands.first(), bands.last()) {
            (Some(first), Some(last)) => (first.0, last.1),
            _ => return None,
        };
        let _ = (band_y0, band_y1);
        let (full_x0, _, full_x1, _) = viz_region_physical(self);
        let rgba = self.framebuffer_rgba();
        let (width, _) = self.physical_size();
        let row_bytes = (width as usize) * 4;
        let mut max_x: Option<u32> = None;
        for y in wy0..wy1 {
            for x in full_x0..full_x1 {
                let off = (y as usize) * row_bytes + (x as usize) * 4;
                let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                if pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE) && !is_near_red(px) {
                    max_x = Some(max_x.map_or(x, |m| m.max(x)));
                }
            }
        }
        let sf = self.scale_factor_for_probe();
        max_x.map(|x| (x as f32) / sf)
    }

    fn recent_frame_bar_right_edge_logical(&self) -> Option<f32> {
        // The most-recent NON-DEGENERATE depth-0 `frame` slot's painted bar
        // (`duration_ns > 0`), read from the EXACT painted rect. We skip the
        // in-flight sliver (`duration_ns = 0`, a ~3px tick at the far-right
        // wall-time origin) so the edge targets the same real completed frame
        // `reference_line_x()` reports the budget boundary for — making an
        // edge-vs-boundary proportionality assertion deterministic on one frame
        // under the side-by-side per-frame geometry.
        with_flame_pane(self, |p| {
            p.painted_bars_detailed()
                .iter()
                .rev()
                .find(|b| b.depth == 0 && b.name == "frame" && b.duration_ns > 0)
                .map(|b| b.rect.origin.x + b.rect.size.width)
        })
    }

    fn recent_frame_bar_left_edge_logical(&self) -> Option<f32> {
        with_flame_pane(self, |p| {
            p.painted_bars_detailed()
                .iter()
                .rev()
                .find(|b| b.depth == 0 && b.name == "frame" && b.duration_ns > 0)
                .map(|b| b.rect.origin.x)
        })
    }

    fn vertical_line_present_at(&mut self, ref_x_logical: f32) -> Option<[u8; 4]> {
        let (x0, y0, x1, y1) = viz_region_physical(self);
        let cx = ((ref_x_logical * self.scale_factor_for_probe()).round() as u32)
            .clamp(x0, x1.saturating_sub(1));
        let rgba = self.framebuffer_rgba();
        let (width, _) = self.physical_size();
        let row_bytes = (width as usize) * 4;
        // Sample a ±1px column band (the line is ~1px wide at logical
        // scale; antialiasing spreads it). Count near-red pixels.
        let mut red_hits = 0u32;
        let mut scanned = 0u32;
        let mut sample: Option<[u8; 4]> = None;
        for y in y0..y1 {
            for dx in [-1i64, 0, 1] {
                let xx = cx as i64 + dx;
                if xx < x0 as i64 || xx >= x1 as i64 {
                    continue;
                }
                let off = (y as usize) * row_bytes + (xx as usize) * 4;
                let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
                if is_near_red(px) {
                    red_hits += 1;
                    if sample.is_none() {
                        sample = Some(px);
                    }
                    break; // count the row once
                }
            }
            scanned += 1;
        }
        if scanned == 0 {
            return None;
        }
        let coverage = red_hits as f32 / scanned as f32;
        if coverage >= REF_LINE_MIN_COVERAGE {
            sample
        } else {
            None
        }
    }

    fn reference_line_x_logical(&self) -> f32 {
        let size = self.size();
        let viz_origin_x = VIZ_PADDING_LOGICAL;
        let viz_width = (size.width - 2.0 * VIZ_PADDING_LOGICAL).max(0.0);
        // Pre-P4.7.13b window-wide fallback, used only when no frame bar has
        // painted yet (an unticked harness).
        let fallback = viz_origin_x + viz_width * 0.95;

        // P4.7.13b — read the EXACT budget-boundary x the pane's paint loop
        // recorded for the most-recent depth-0 `frame` slot (single source of
        // truth: `frame_origin_x + FRAME_BUDGET_NS · scale_x`, clamped to the
        // viz right edge — exactly where an over-budget marker draws). This is
        // the production value, not a reconstruction, so it survives the
        // viz-right clamp + the window-wide wall-time scale with no distortion.
        // Falls back to the pre-P4.7.13b window-wide column only for an
        // unpainted pane (no frame slot recorded).
        with_flame_pane(self, |p| p.reference_line_x()).unwrap_or(fallback)
    }
}

/// Borrow the root [`FrameFlameGraphPane`] from the harness's live arena.
/// The pane IS the App root in [`new_pane_harness`], so the root `WidgetId`
/// downcasts directly to it — the same arena-downcast surface the per-test
/// `with_pane` helpers (`p4_4_2`, `p4_4_6b`, …) use to read pane-local
/// painted state. Used by [`FlameWitnessHarness::reference_line_x_logical`]
/// to read the pane's recorded horizontal-geometry budget boundary
/// (`FrameFlameGraphPane::reference_line_x`).
fn with_flame_pane<R>(
    harness: &HeadlessHarness<WidgetApp>,
    f: impl FnOnce(&FrameFlameGraphPane) -> R,
) -> R {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let pane = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<FrameFlameGraphPane>()
        .expect("the pane-render harness root IS a FrameFlameGraphPane");
    f(pane)
}

// ─── internal helpers ────────────────────────────────────────────────────

/// Probe-side scale factor accessor. The harness paints at scale 1.0 in
/// v0.1 (`headless.rs` default), and physical == logical; we read it back
/// from `physical_size / size` so the helper is robust if a future card
/// raises the scale factor.
trait ScaleProbe {
    fn scale_factor_for_probe(&self) -> f32;
}
impl ScaleProbe for HeadlessHarness<WidgetApp> {
    fn scale_factor_for_probe(&self) -> f32 {
        let (w, _) = self.physical_size();
        let lw = self.size().width.max(1.0);
        (w as f32) / lw
    }
}

/// Compute the pane's viz region in PHYSICAL pixels. The pane is the App
/// root painted across the full surface, so its bounds == the surface;
/// the viz region is below the header strip and inside the padding
/// (`flame_graph.rs:327-331`).
fn viz_region_physical(h: &HeadlessHarness<WidgetApp>) -> (u32, u32, u32, u32) {
    let (pw, ph) = h.physical_size();
    let sf = {
        let lw = h.size().width.max(1.0);
        (pw as f32) / lw
    };
    let x0 = ((VIZ_PADDING_LOGICAL * sf).round() as u32).min(pw);
    let y0 = ((VIZ_TOP_OFFSET_LOGICAL * sf).round() as u32).min(ph);
    let x1 = (((h.size().width - VIZ_PADDING_LOGICAL) * sf).round() as u32).min(pw);
    let y1 = (((h.size().height - VIZ_PADDING_LOGICAL) * sf).round() as u32).min(ph);
    (x0, y0, x1.max(x0), y1.max(y0))
}

/// Margin (logical px) on each side of the reference-line x that the bar
/// scan excludes, so the unconditional ref line (and its antialiasing) is
/// never counted as bar fill.
const REF_LINE_EXCLUDE_MARGIN: f32 = 6.0;

/// Compute the **bar-scan** sub-region in PHYSICAL pixels: the viz region
/// with the reference-line column band excised (x capped to
/// `ref_x - REF_LINE_EXCLUDE_MARGIN`). The 16.6ms reference line is drawn
/// UNCONDITIONALLY at HEAD (`flame_graph.rs:399-420`) spanning the full viz
/// height; scoping the bar scan to exclude it means
/// [`detect_bar_rows`] / `non_background_pixels_in_viz` measure ACTUAL bar
/// fill, never the ref line. The ref line itself is witnessed separately
/// by [`FlameWitnessHarness::vertical_line_present_at`].
fn bar_scan_region_physical(h: &HeadlessHarness<WidgetApp>) -> (u32, u32, u32, u32) {
    let (x0, y0, x1, y1) = viz_region_physical(h);
    let sf = {
        let (pw, _) = h.physical_size();
        let lw = h.size().width.max(1.0);
        (pw as f32) / lw
    };
    let viz_origin_x = VIZ_PADDING_LOGICAL;
    let viz_width = (h.size().width - 2.0 * VIZ_PADDING_LOGICAL).max(0.0);
    let ref_x_logical = viz_origin_x + viz_width * 0.95;
    let cap_logical = (ref_x_logical - REF_LINE_EXCLUDE_MARGIN).max(viz_origin_x);
    let cap_phys = ((cap_logical * sf).round() as u32).clamp(x0, x1);
    (x0, y0, cap_phys.max(x0), y1)
}

/// Detect distinct Y-bands (rows) of WIDE bar fill inside `region`. A row
/// is a maximal run of consecutive scanlines that each carry a non-background
/// (non-red) horizontal run ≥ [`MIN_BAR_RUN_PX`]; consecutive bar-bearing
/// scanlines collapse into one row, and a gap of ≥1 background scanline
/// separates rows. Returns the `(y_start, y_end)` of each detected row.
///
/// **Why the width filter.** The harness reads the most-recent COMPLETED
/// frame (wide bars, ~600px) PLUS the painting tick's own in-flight frame
/// (a degenerate ~1px sliver, `duration_ns = 0`). The width filter keeps
/// the depth measurement scoped to the completed frame's bars and discards
/// the in-flight sliver — so the helper measures the **depth axis** of one
/// real frame, exactly the card's intent (the card permits "scan depth
/// within a single frame's sub-region"; the width filter is the
/// pixel-space equivalent of that scoping).
///
/// **Discrimination (AC 4 / Risk 5).** Returns the *number of distinct
/// wide Y-bands*. A flat completed-frame render (frame + widget bars on one
/// Y-band) → 1 row; a depth-stacked render (P4.4.1: `frame` row +
/// `widget::*` row) → ≥2 rows. The
/// [`detect_bar_rows_returns_two_on_two_band_fixture`] discrimination
/// fixture proves the flip on a synthetic two-band buffer.
fn detect_bar_rows(
    h: &mut HeadlessHarness<WidgetApp>,
    region: (u32, u32, u32, u32),
) -> Vec<(u32, u32)> {
    let (width, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    detect_bar_rows_in_buffer(&rgba, width, region)
}

/// Pure row-detector over an RGBA buffer + region — the algorithm behind
/// [`detect_bar_rows`], factored out so the discrimination fixture
/// ([`detect_bar_rows_returns_two_on_two_band_fixture`]) can prove the
/// helper flips on a synthetic buffer without needing a real harness.
///
/// A row is a maximal run of consecutive scanlines that each contain a
/// non-background run ≥ [`MIN_BAR_RUN_PX`]; a gap of ≥1 background scanline
/// separates rows. The reference line (near-red) is excluded so an
/// over-budget red line does not register as a bar row.
fn detect_bar_rows_in_buffer(
    rgba: &[u8],
    width: u32,
    region: (u32, u32, u32, u32),
) -> Vec<(u32, u32)> {
    let (x0, y0, x1, y1) = region;
    let row_bytes = (width as usize) * 4;
    let mut rows = Vec::new();
    let mut in_row = false;
    let mut row_start = 0u32;
    for y in y0..y1 {
        let mut run = 0u32;
        let mut bar_line = false;
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            let px = [rgba[off], rgba[off + 1], rgba[off + 2], rgba[off + 3]];
            if pixel_distinct(px, PANE_FALLBACK_BG, BG_TOLERANCE) && !is_near_red(px) {
                run += 1;
                if run >= MIN_BAR_RUN_PX {
                    bar_line = true;
                    break;
                }
            } else {
                run = 0;
            }
        }
        if bar_line && !in_row {
            in_row = true;
            row_start = y;
        } else if !bar_line && in_row {
            in_row = false;
            rows.push((row_start, y));
        }
    }
    if in_row {
        rows.push((row_start, y1));
    }
    rows
}

/// **Discrimination demonstration (AC 4 / Risk 5).** Builds a synthetic
/// RGBA buffer filled with the pane background, paints TWO horizontal
/// bands of white bar fill separated by a background gap, and asserts the
/// row detector returns exactly **2**. Then proves the same detector
/// returns **1** when only one band is painted. A helper that cannot tell
/// flat (1) from stacked (2) is not a witness — this binds the
/// `count_distinct_bar_rows == 1` HEAD value to a detector that genuinely
/// measures distinct Y-bands, so P4.4.1's `>= 2` flip is meaningful.
#[must_use]
pub fn detect_bar_rows_returns_two_on_two_band_fixture() -> bool {
    const W: u32 = 100;
    const H: u32 = 60;
    let row_bytes = (W as usize) * 4;
    let mut buf = vec![0u8; (H as usize) * row_bytes];
    // Fill with pane background.
    for px in buf.chunks_exact_mut(4) {
        px.copy_from_slice(&PANE_FALLBACK_BG);
    }
    let region = (0u32, 0u32, W, H);

    // One-band fixture first (white band y∈[10,15)).
    let mut one = buf.clone();
    paint_band(&mut one, W, 10, 15, 20, 80, [0xFF, 0xFF, 0xFF, 0xFF]);
    let one_rows = detect_bar_rows_in_buffer(&one, W, region);
    if one_rows.len() != 1 {
        return false;
    }

    // Two-band fixture (white bands y∈[10,15) and y∈[30,35), gap between).
    let mut two = buf;
    paint_band(&mut two, W, 10, 15, 20, 80, [0xFF, 0xFF, 0xFF, 0xFF]);
    paint_band(&mut two, W, 30, 35, 20, 80, [0xFF, 0xFF, 0xFF, 0xFF]);
    let two_rows = detect_bar_rows_in_buffer(&two, W, region);
    two_rows.len() == 2
}

/// Paint a solid horizontal band `[y0,y1) × [x0,x1)` of `color` into an
/// RGBA buffer (test fixture helper).
fn paint_band(buf: &mut [u8], width: u32, y0: u32, y1: u32, x0: u32, x1: u32, color: [u8; 4]) {
    let row_bytes = (width as usize) * 4;
    for y in y0..y1 {
        for x in x0..x1 {
            let off = (y as usize) * row_bytes + (x as usize) * 4;
            buf[off..off + 4].copy_from_slice(&color);
        }
    }
}

/// Near-red detector for the 16.6ms reference line. The line is
/// `Color::rgb(0xFF, 0x3B, 0x30)` (macOS systemRed, `flame_graph.rs:419`)
/// possibly alpha-blended over the `#333336` background. "Red" here means
/// R clearly dominant over G and B and reasonably high — distinct from
/// both the dark-grey background and the white-ish bar fills.
fn is_near_red(px: [u8; 4]) -> bool {
    let r = px[0] as i32;
    let g = px[1] as i32;
    let b = px[2] as i32;
    r >= 0x80 && r.saturating_sub(g) >= 0x40 && r.saturating_sub(b) >= 0x40
}

/// Per-channel tolerance-band distinctness — re-implemented here (the
/// platform `pixel_distinct` is private). True iff `actual` differs from
/// `expected` by more than `tol` on any single channel.
fn pixel_distinct(actual: [u8; 4], expected: [u8; 4], tol: u8) -> bool {
    actual[0].abs_diff(expected[0]) > tol
        || actual[1].abs_diff(expected[1]) > tol
        || actual[2].abs_diff(expected[2]) > tol
        || actual[3].abs_diff(expected[3]) > tol
}

// ─── P4.15.17 / ruling-14 (B) — depth-≥3 layout-heavy/COLD frame anchor ──
//
// Post-P4.15.13 swap + P4.15.15 nothing-dirty skip-gate, a STEADY warm frame
// is skip-thin: its layout phase is near-zero-duration (the amber `layout::*`
// bars rasterize to the 3px `MIN_TICK_PX` floor + are overdrawn by the wide
// `paint::pass` step at the same depth), and the most-recent COMPLETED frame
// the pane renders in Recent mode only reaches depth 2
// (`frame → paint::pass → widget::paint`). The two depth/structure pixel
// witnesses (`p4_7_13` distinct-hue, `p4_7_redx` W3 depth≥3 + area-fill) need
// a frame that genuinely exercises depth ≥3 with a span tree whose phases are
// laid out on DISTINCT, sampleable bands — the scenario the witnesses intend.
//
// This helper drives a real signal-writing producer with nested application
// work spans during paint. A >=3-deep trace is a renderer fixture contract,
// independent of whether the framework wraps each paint with paint::pass.
// It selects the frame that contains that work, avoiding subsequent idle
// frames. A ring assertion requires a real signal::set parented to the inner
// work span, so deleting the producer write cannot silently pass.
//
// The consumer paints that selected frame through the production runtime.
// No hand-built ring or paint context is used. This does NOT claim to repair
// the separately reported frame→paint::pass→widget::paint instrumentation gap.

/// Real signal-writing producer whose application spans supply a deep frame
/// for the classic renderer's depth, containment, and area-fill witnesses.
struct SignalDepthRoot {
    dirty_src: openapp_signals::Signal<u32>,
}
impl SignalDepthRoot {
    fn new() -> Self {
        Self {
            dirty_src: openapp_signals::Signal::new(0u32),
        }
    }
    fn bump(&self) {
        let n = self.dirty_src.peek().wrapping_add(1);
        self.dirty_src.set(n);
    }
}
impl openapp_widget::Renderable for SignalDepthRoot {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // dr-03: give the depth witness real nested application work. The
        // runtime no longer guarantees a paint::pass wrapper around a widget
        // paint, so a signal write alone can be only depth 2. This genuine
        // producer span preserves the >=3 assertion without fabricating records.
        let work = openapp_trace::span_enter!("app::depth_work");
        let detail = openapp_trace::span_enter!("app::depth_detail");
        self.bump();
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(0x20, 0x20, 0x28)),
        );
        openapp_trace::span_exit!(detail);
        openapp_trace::span_exit!(work);
    }
}
impl openapp_widget::Widget for SignalDepthRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut openapp_widget::EventCtx<'_>,
        _e: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "SignalDepthRoot"
    }
}

/// **P4.15.17 / ruling-14 (B).** Drive a force-dirty signal-writing producer to
/// emit a depth-≥3 application-work frame into the shared ring, then return a
/// [`FrameFlameGraphPane`] harness with that frame SELECTED (Timeline mode) and
/// painted, so `painted_bars_detailed()` reads the actual producer frame's
/// subtree as a classic stacked flame with distinct sampleable bands.
///
/// `producer_ticks` ≥ 2 ensures a completed producer frame exists. The frame
/// containing application work is selected. Must run inside [`super::on_main`].
#[must_use]
pub fn new_selected_depth3_pane_harness(producer_ticks: usize) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // (1) Producer half — force-dirty signal writer → depth-3 cold frames.
    {
        let app = WidgetApp::new_once(|| WidgetApp::root(SignalDepthRoot::new()));
        let mut prod = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        for _ in 0..producer_ticks.max(2) {
            let _ = prod.tick();
        }
        // `prod` drops here; the shared process-global ring retains its frames.
    }
    // The deep fixture still requires the real signal producer: deleting
    // its write must fail even though the explicit work spans remain.
    with_current_subscriber(|sub| {
        let records: Vec<_> = sub.records().collect();
        assert!(
            records.iter().any(|r| {
                r.kind == TraceKind::Event
                    && r.name == "signal::set"
                    && records.iter().any(|parent| {
                        parent.id == r.parent
                            && parent.kind == TraceKind::SpanEnter
                            && parent.name == "app::depth_detail"
                    })
            }),
            "depth fixture must contain a real signal write inside application work"
        );
    })
    .expect("producer subscriber installed");
    // Select the frame that actually contains producer work. A later idle
    // tick may be the ring's final frame and contain no application paint.
    let frame_id = with_current_subscriber(|sub| {
        let enters: Vec<_> = sub
            .records()
            .filter(|r| r.kind == TraceKind::SpanEnter)
            .collect();
        let work = enters
            .iter()
            .rev()
            .find(|r| r.name == "app::depth_work")
            .expect("the real producer must emit nested application work");
        let mut parent = work.parent;
        for _ in 0..64 {
            let id = parent.expect("producer work must be inside a frame");
            let record = enters
                .iter()
                .find(|r| r.id == Some(id))
                .expect("producer ancestry must remain in the ring");
            if record.name == "frame" {
                return id;
            }
            parent = record.parent;
        }
        panic!("producer frame ancestry exceeded 64 hops")
    })
    .expect("the producer subscriber is installed");
    // (2) Consumer half — the flame pane, with the producer frame selected.
    let mut pane = FrameFlameGraphPane::new();
    pane.frame_window = producer_ticks.max(2) + 4;
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(pane)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let fid = frame_id;
        let runtime = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime seeded");
        let root = runtime.root().expect("pane root pinned");
        let arena_ref = runtime.arena();
        let p = (arena_ref.get(root).expect("root resolves") as &dyn ::std::any::Any)
            .downcast_ref::<FrameFlameGraphPane>()
            .expect("pane-render harness root IS a FrameFlameGraphPane");
        p.set_flame_mode(openapp_devtools::FlameMode::Timeline);
        p.select_frame(fid);
    }
    // Tick so the pane paints the SELECTED frame's subtree (Timeline drill).
    let _ = h.tick();
    h
}
