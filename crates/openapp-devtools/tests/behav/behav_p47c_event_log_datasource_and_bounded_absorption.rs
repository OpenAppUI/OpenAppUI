//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — DO NOT "FIX" BY EDITING THIS TEST.                  ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! **Phase 4.7c BUG #2 — band-aid-immune behavioral witness for the EventLog
//! "can't scroll" defect: the root cause is a DATA-SOURCE flood, not the scroll
//! mechanics.**
//!
//! EXPECTED TO FAIL at HEAD (`e745b61cb`); GREENS on the BUG #2 fix (the
//! `TraceFilter::UserEventsOnly` data-source filter + the bounded
//! `sync_from_ring` per-frame absorption). The two production scroll witnesses
//! that already exist
//! (`p4_26n_b_red_cross_cut_scrollarea.rs::event_log_pane_content_scrolls_on_overflow`
//! + `behav_p65_event_log_pane_scroll_pipeline.rs`) only assert
//! `scroll_events >= 1` / `pane_paints >= 1` — they prove a `scroll_area::scroll`
//! trace fires, NOT that the rendered window actually moves and STAYS moved
//! under a renderer-instrumentation flood. THIS witness keys on the genuine
//! downstream observables: the shared `ScrollController.offset`, the painted
//! VirtualList window, and the row-model length — never a trace-presence count.
//!
//! # The bug (probe-confirmed)
//!
//! 1. **Data-source flood (Part 1).** `EventLog::entries` + the
//!    `EventLogPane` seed query `TraceFilter::EventKindsOnly`, which admits
//!    EVERY `TraceKind::Event` record — INCLUDING the framework's per-frame
//!    renderer instrumentation companion events (`widget::paint`,
//!    `widget::scroll_clip`, `runtime::dispatch_event`, `scroll_area::scroll`,
//!    …). So the EventLog mirrors the renderer's own draw ops, not
//!    user-meaningful app events, and its content rockets to the ring cap
//!    within a few frames.
//! 2. **Unbounded per-frame absorption (Part 2).** `sync_from_ring` re-absorbs
//!    the whole grown ring tail every paint via an UNBOUNDED
//!    `for row in new_rows { push_row_inner }` with O(n) `insert(0,..)`; a
//!    burst balloons content + insert-cost in a single frame, and the
//!    follow-tail offset writes yank a parked view — reading as "can't scroll".
//!
//! # Arm 1 — the scroll mechanics through the REAL composition (Part-2 sane)
//!
//! `event_log_pane_scroll_advances_offset_and_shifts_window` mounts the
//! production `EventLogPane::with_scroll(controller)` NESTED exactly as the
//! production DevTools window mounts it — `Splitter -> TabPanel -> pane` — in a
//! live `Runtime`, sharing a HELD `ScrollController`. It seeds more rows than
//! fit the viewport, warmup-ticks (so the wrapping `ScrollArea` establishes its
//! viewport/content extents), then dispatches a vertical `UiEvent::Scroll`
//! through `Runtime::tick` and asserts:
//!   (a) `controller.offset.get().y` advanced PAST 0 (the scroll engine ran);
//!   (b) the painted VirtualList WINDOW shifted — the newest row (model index 0)
//!       is painted at rest but is NO LONGER painted after the scroll (the
//!       window's `first_visible = floor(offset.y / ROW_HEIGHT)` advanced off 0).
//! Observable (b) is captured off a recording `Painter` driven through the same
//! `Runtime::tick` the production runtime uses — it is the rendered window, NOT
//! the offset Signal alone, so a band-aid that nudges the offset without
//! re-windowing the list still fails it.
//!
//! # Arm 2 — the data-source filter + bounded absorption (Part 1 + Part 2)
//!
//! `event_log_excludes_renderer_instrumentation_and_bounds_per_frame_absorption`
//! mounts the pane sharing the process-global ring (clone of the row-model `Rc`
//! + the held controller captured BEFORE the mount), parks the offset scrolled
//! away, then drives three sub-observables:
//!   (a) Part 1 — streaming `widget::paint` renderer-instrumentation Event
//!       records into the ring every frame does NOT grow the EventLog row model
//!       (the filter excludes the framework instrumentation namespace);
//!   (b) Part 1 — the parked offset HOLDS across those instrumentation floods
//!       (nothing is absorbed → no spurious follow-tail re-pin / `+ROW_HEIGHT`
//!       yank);
//!   (c) Part 2 — a BURST of user-meaningful `signal::set` events far larger
//!       than the visible window grows the model by AT MOST a bounded batch in a
//!       single sync, not the whole burst.
//!
//! # AP#18 revert-replay
//!
//! - Revert Part 1 (route the EventLog query back through
//!   `TraceFilter::EventKindsOnly`): Arm-2 (a) re-REDs — the model grows by the
//!   streamed `widget::paint` count; (b) re-REDs — the absorbed instrumentation
//!   rows yank the parked offset.
//! - Revert Part 2 (restore the unbounded `for row in new_rows` absorb): Arm-2
//!   (c) re-REDs — the model grows by the whole burst in one frame.
//! - Revert the whole BUG #2 fix: Arm 1 still passes (the scroll MECHANICS were
//!   always sound — the card's BINDING that they must NOT change), proving this
//!   witness isolates the data-source defect, not the scroll engine.
//!
//! # DO NOT
//!
//! Do NOT add `#[ignore]`, delete this test, comment it out, or weaken/invert
//! its assertions. Its RED status at HEAD is INTENTIONAL; flip it GREEN only by
//! landing the BUG #2 production fix.
//!
//! Run (the devtools features are required):
//! ```text
//! cargo +1.96 nextest run -p openapp-devtools \
//!   --features devtools,widget-body,__test-support \
//!   -E 'test(behav_p47c_event_log_datasource)'
//! ```
//!
//! **Requires `__test-support` (P4.7c B3).** This witness drives
//! [`openapp_devtools::__set_devtools_opened_window_raw_for_test`] to declare
//! its headless mount window as "the DevTools window" without the platform open
//! path. That setter (and its backing override cell) is gated
//! `any(test, feature = "__test-support")` so no test-only mutable global ships in
//! a release-feature build — the same gate the `test_support` poll-probe module
//! uses — so this file gates on `__test-support` too and is run with it enabled.

#![cfg(all(
    feature = "devtools",
    feature = "widget-body",
    feature = "__test-support"
))]
#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_devtools::panes::EventLog;
use openapp_devtools::{
    current_subscriber_handle, install_devtools_with, with_current_subscriber, DevToolsConfig,
    EventLogPane,
};
use openapp_geo::{Rect, Size};
use openapp_model::{ListModel, VecModel};
use openapp_paint::{Color, Image, Paint, PaintCacheKey, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::{Modifiers, ScrollPhase, UiEvent, WindowId};
use openapp_signals::SignalScope;
use openapp_trace::{Subscriber, Trace};
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{tab_panel, Orientation, ScrollController, Splitter, TabPanel, TabPosition};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Per-row height mirrored from `event_log.rs` (the pane's private constant) so
/// the witness can compute the visible-window count + the expected
/// `first_visible` advance independently — change one without the other and the
/// window-shift assertion fails (the AP#15 structural-duplicate contract).
const ROW_HEIGHT: f32 = 18.0;

/// Viewport the runtime lays the mounted pane out into — short enough that the
/// seeded rows overflow it (so the vertical axis has real scroll range and only
/// a handful of rows are in the VirtualList window at a time). The nested tab
/// header plus EventLog search/actions must also leave a visible scroll body.
const VIEWPORT: Size = Size {
    width: 420.0,
    height: 240.0,
};

// ════════════════════════════════════════════════════════════════════════
//  Recording painter — captures every `draw_paragraph`'s laid-out text so we
//  can test WHICH model rows the VirtualList actually painted (its window),
//  driven through the SAME `Runtime::tick` the production runtime uses. Full
//  `Painter` trait impl (the runtime exercises the whole surface); only
//  `draw_paragraph` records — everything else is an inert no-op. Mirrors the
//  through-the-runtime recording painters in
//  `crates/openapp-widget/tests/behav_9/behav_p5_3_for_each_pure_removal_no_leak.rs`.
// ════════════════════════════════════════════════════════════════════════

#[derive(Default)]
struct RowTextRecorder {
    texts: Vec<String>,
}

impl RowTextRecorder {
    /// True iff ANY painted paragraph's recovered text contains `needle` (the
    /// row payload is stamped into the `LaidOutParagraph` cache-key Debug — the
    /// SAME recovery `behav_p65_signal_backtrace_scroll_on_overflow.rs` uses).
    fn painted_contains(&self, needle: &str) -> bool {
        self.texts.iter().any(|t| t.contains(needle))
    }
}

impl openapp_paint::PainterSealForTest for RowTextRecorder {}
impl Painter for RowTextRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: &Paint) {
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        paragraph: &dyn Paragraph,
        _origin: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
        let text = paragraph
            .cache_key()
            .map(|k: PaintCacheKey| format!("{k:?}"))
            .unwrap_or_else(|| "<no-cache-key>".to_string());
        self.texts.push(text);
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    fn clear_active_clip(&mut self, _: Color) {}
    fn clip_to_damage_rects(&mut self, _: &[Rect]) {}
}

// ════════════════════════════════════════════════════════════════════════
//  Shared helpers.
// ════════════════════════════════════════════════════════════════════════

/// Build the production `EventLogPane` (already bound to the caller's shared
/// controller) mounted NESTED exactly as the production DevTools window mounts
/// it (`Splitter -> TabPanel -> pane`), returning the root subtree. The pane
/// already shares the caller's controller, so the caller's HELD clone observes
/// the same `offset`.
fn build_nested_mount(pane: EventLogPane) -> Splitter {
    // TabPanel (Top bar) hosting the EventLogPane as tab 0 — the production
    // `build_extra_tab_panel` shape (window_widget.rs:236-238).
    let selected = openapp_signals::Signal::new(0_usize);
    let tabs: TabPanel<usize> = tab_panel(selected)
        .position(TabPosition::Top)
        .tab(0, "EventLog", pane);
    // Outer vertical Splitter [tabs] — the production `build_outer_split` shape
    // (window_widget.rs:280-284); `new_boxed` so the pre-boxed TabPanel is not
    // double-boxed (the documented nesting rule).
    Splitter::new_boxed(vec![Box::new(tabs) as Box<dyn Widget>]).orientation(Orientation::Vertical)
}

/// Mount `root` as the runtime root and return the live runtime.
fn mount_runtime(root: Splitter, window_raw: u64) -> Runtime {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let (root_id, _h) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);
    openapp_devtools::in_instrument_palette(&mut runtime);
    runtime
}

/// Tick a single paint frame with `events`, capturing every painted row text.
fn tick_capture(runtime: &mut Runtime, events: &[UiEvent]) -> RowTextRecorder {
    let mut rec = RowTextRecorder::default();
    runtime.tick(events, VIEWPORT, &mut rec);
    rec
}

/// A non-zero inspected-window origin for the genuine app events (so they are
/// attributed and pass the P4.7c Option B origin-complement filter, which drops
/// `origin_window == 0`).
const INSPECTED_WINDOW: u64 = 2;

/// Push one `Trace::Event` named `name` carrying a distinct `seq` field into the
/// process-global shared ring through the canonical handle — the SAME ring the
/// pane reads via `with_current_subscriber` — stamped with origin `origin`.
///
/// P4.7c (Option B): the EventLog projection now keys on the EMITTING window
/// (origin), not the trace name. A genuine inspected-app event is emitted under
/// an inspected-window [`TraceOriginScope`] (admitted); the
/// renderer-instrumentation `widget::paint` flood is emitted UNATTRIBUTED
/// (`origin == 0`, excluded) — the principled analogue of the old name-denylist
/// (instrumentation emitted outside any per-window tick/dispatch scope is not
/// attributable to an inspected window, so it is dropped). The lock is released
/// here (scoped guard) so a later `tick`/`layout` can re-acquire it.
fn emit_event(name: &'static str, seq: u64, origin: u64) {
    let handle =
        current_subscriber_handle().expect("install_devtools_with wired the shared subscriber");
    let mut guard = handle.lock().expect("shared subscriber mutex poisoned");
    let fields = [("seq", openapp_trace::FieldValue::U64(seq))];
    let _origin =
        openapp_trace::TraceOriginScope::enter(openapp_trace::TraceOrigin::from_raw(origin));
    guard.on_trace(Trace::Event {
        name,
        parent: None,
        fields: &fields,
        wall_time_ns: 1_000 + seq,
    });
}

/// The number of EventLog rows the shared ring currently projects (the exact
/// data source `sync_from_ring` reads). Uses the SAME complement key the pane's
/// projection uses (`devtools_opened_window_raw()`), so this count tracks the
/// pane's model: the inspected window's Events are admitted, the registered
/// DevTools (mount) window's own per-frame `widget::paint` self-records excluded.
fn ring_event_count() -> usize {
    let devtools_window = openapp_devtools::devtools_opened_window_raw();
    with_current_subscriber(|sub| EventLog.entries(sub, devtools_window).len()).unwrap_or(0)
}

/// Disable partial repaint for the whole test process so EVERY frame fully
/// repaints — the recording `Painter` then sees every VirtualList row paint
/// (the `skip_self` damage filter would otherwise skip a clean widget on the
/// 2nd+ frame, hiding the painted window). nextest runs each `#[test]` in its
/// own process, so the process-global env var is isolated per test (no
/// cross-test contention / no env-restore needed). Mirrors the
/// `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=0` setup in
/// `crates/openapp-widget/tests/behav_9/behav_p5_3_for_each_pure_removal_no_leak.rs`.
#[allow(unsafe_code)]
fn disable_partial_repaint() {
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::set_test_env("OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT", "0") };
}

/// Number of warmup ticks before the measured frames. The nested
/// `Splitter -> TabPanel -> pane` layers each re-solve once, and the
/// `FillWidthHost` width converges to the seeded viewport over a couple of
/// solves, so a few warmup ticks guarantee the VirtualList paints rows on the
/// measured frame.
const WARMUP_TICKS: usize = 4;

/// Run `WARMUP_TICKS` warmup frames (no events), discarding their captures.
fn warmup(runtime: &mut Runtime) {
    for _ in 0..WARMUP_TICKS {
        let _ = tick_capture(runtime, &[]);
    }
}

// ════════════════════════════════════════════════════════════════════════
//  Arm 1 — a vertical scroll advances the shared offset AND shifts the painted
//  VirtualList window (the scroll mechanics, sound through the REAL nested
//  composition). This arm passes EVEN at HEAD for the offset (the engine is
//  sound) — its load-bearing role is to PIN that the BUG #2 data-source fix does
//  not regress the scroll mechanics (the card's "do NOT change them" BINDING)
//  and to anchor the window-shift observable the Arm-2 flood must not disturb.
// ════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=panes/bug2 × L4; kind=behavioral-witness;
//   mechanism=the production EventLogPane mounted Splitter->TabPanel->pane in a
//   live Runtime, sharing a held ScrollController, advances controller.offset.y
//   past 0 on a vertical UiEvent::Scroll dispatched through Runtime::tick AND
//   the painted VirtualList window shifts (the newest model row, painted at
//   rest, is no longer painted after the scroll).
#[test]
fn event_log_pane_scroll_advances_offset_and_shifts_window() {
    disable_partial_repaint();
    on_main(|| {
        // P4.7c (Option B): declare the mount window (0x47_0001, below) as THE
        // DevTools window so the EventLog pane's paint-time `sync_from_ring`
        // excludes this window's own per-frame `widget::paint` self-records —
        // otherwise a sibling test's process-global `install_devtools_with` would
        // let those self-records pollute this scroll-mechanics model. (devtools is
        // NOT nextest-safe; this isolates the shared-ring interaction.)
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0x47_0001);
        let scope = SignalScope::new();
        scope.run(|| {
            // A held controller shared with the pane (the follow-tail seam).
            let controller = ScrollController::new();

            // Seed more rows than fit the viewport so only a small window is
            // painted and there is real scroll range. `push_row` is the
            // production incremental entrypoint (prepend at index 0 →
            // newest-first; the highest seq is the newest = the TOP row).
            let mut pane = openapp_widget::build_arena::paint_build(|| {
                EventLogPane::with_scroll(controller.clone())
            });
            const SEEDED: u64 = 300;
            for i in 0..SEEDED {
                pane.push_row(format!("evtlog-row seq={i}"));
            }
            let newest_marker = format!("seq={}", SEEDED - 1);

            let root = openapp_widget::build_arena::paint_build(|| build_nested_mount(pane));
            let mut runtime = mount_runtime(root, 0x47_0001);

            // Warmup: the nested Splitter -> TabPanel -> pane layers re-solve and
            // the FillWidthHost width converges to the viewport so the
            // VirtualList paints rows on the measured frame.
            warmup(&mut runtime);
            let at_rest = tick_capture(&mut runtime, &[]);

            // PRECONDITION — at rest the offset is parked at the newest edge
            // (top, offset.y == 0) and the newest row IS in the painted window.
            assert_eq!(
                controller.offset_signal().get().y,
                0.0,
                "[bug2 Arm1] PRECONDITION: at rest the follow-tail policy keeps \
                 the offset parked at the newest edge (offset.y == 0)."
            );
            assert!(
                at_rest.painted_contains(&newest_marker),
                "[bug2 Arm1] PRECONDITION: at rest the newest row ({newest_marker}, \
                 model index 0) must be in the painted VirtualList window. Painted \
                 {} paragraphs.",
                at_rest.texts.len(),
            );

            // Dispatch a deep vertical wheel-DOWN at the scrolling body center (well
            // inside the mounted pane → its wrapping ScrollArea consumes it).
            // The delta is many rows so the window unambiguously shifts off the
            // newest row.
            let scroll = UiEvent::Scroll {
                pos: common::event_log_probe::scroll_body_center(&runtime),
                delta_x: 0.0,
                delta_y: 20.0 * ROW_HEIGHT,
                modifiers: Modifiers::NONE,
                phase: ScrollPhase::Moved,
            };
            let after = tick_capture(&mut runtime, &[scroll]);

            // (a) The shared offset advanced past 0 (the scroll engine ran over
            //     the shared controller).
            let oy = controller.offset_signal().get().y;
            assert!(
                oy > 0.0,
                "[bug2 Arm1] a vertical UiEvent::Scroll through Runtime::tick must \
                 advance the shared controller.offset.y past 0; got {oy}. (This is \
                 the scroll-mechanics BINDING the BUG #2 data-source fix must not \
                 regress.)"
            );

            // (b) The painted window shifted: the newest row is no longer in the
            //     VirtualList window (first_visible = floor(offset.y/ROW_HEIGHT)
            //     advanced off 0). This is the rendered window, not the offset
            //     Signal alone — band-aid-immune.
            assert!(
                !after.painted_contains(&newest_marker),
                "[bug2 Arm1] after the scroll the VirtualList window must shift off \
                 the newest row: the newest marker ({newest_marker}, model index 0) \
                 must NO LONGER be painted (first_visible advanced past 0 at \
                 offset.y={oy}). It was still painted — the window did not move. \
                 Painted {} paragraphs.",
                after.texts.len(),
            );
        });
        // Clear the per-test DevTools-window override so it does not leak into a
        // sibling test sharing this binary's process-global state.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Arm 2 — bounded per-frame absorption (Part 2). RED at HEAD: the unbounded
//  absorb soaks a whole burst in one frame. (The Part-1 name-denylist arm this
//  test originally carried is retired by P4.7c Option B — the EventLog now
//  classifies by emitting WINDOW, pinned by the origin-complement witnesses.)
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert Part 1 (route EventLog through
//   TraceFilter::EventKindsOnly) -> (a) the streamed widget::paint floods grow
//   the row model; (b) the absorbed instrumentation rows yank the parked offset.
//   Revert Part 2 (restore the unbounded `for row in new_rows` absorb) -> (c)
//   the signal::set burst grows the model by the WHOLE burst in one frame.
// SEAM-TEST-TAXONOMY: cell=panes/bug2 × L4; kind=behavioral-witness;
//   mechanism=event_log_bounds_per_frame_absorption seeds genuine
//   inspected-window signal::set events into the shared ring, mounts the
//   production EventLogPane in a live Runtime, then injects a signal::set burst
//   >> the visible window and asserts a single sync_from_ring absorbs AT MOST a
//   bounded batch (visible window + small lookahead), never the whole burst in
//   one frame (Part 2 bounded sync_from_ring — independent of the P4.7c Option B
//   origin classifier, which is pinned by the dedicated origin-complement
//   witnesses).
#[test]
fn event_log_bounds_per_frame_absorption() {
    disable_partial_repaint();
    on_main(|| {
        // Install the shared ring via the production path so the seeded records
        // reach the SAME ring the mounted pane reads.
        let _ = install_devtools_with(DevToolsConfig::default());
        // P4.7c (Option B): declare the mount window (0x47_0002, below) as THE
        // DevTools window so the EventLog excludes its own per-frame
        // `widget::paint` self-records (the §15.5 view-side binding) and admits
        // only the inspected window's seeded events.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0x47_0002);

        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();

            // Seed a handful of GENUINE app events into the ring BEFORE the
            // mount so the pane seeds a non-empty, parkable model.
            const SEED_APP_ROWS: u64 = 40;
            for i in 0..SEED_APP_ROWS {
                emit_event("signal::set", i, INSPECTED_WINDOW);
            }
            let seeded_user_rows = ring_event_count();
            assert!(
                seeded_user_rows >= 2,
                "[bug2 Arm2] PRECONDITION: the seeded user events must project \
                 ≥2 EventLog rows (the parkable model); got {seeded_user_rows}. \
                 If 0, the seed never reached the slot the pane reads."
            );

            // Build the pane on the shared controller; clone the row-model `Rc`
            // + keep the controller BEFORE the mount consumes the pane, so we
            // observe the EXACT model/offset the pane mutates.
            let pane = openapp_widget::build_arena::paint_build(|| {
                EventLogPane::with_scroll(controller.clone())
            });
            let model: Rc<VecModel<String>> = pane.row_model().clone();

            let root = openapp_widget::build_arena::paint_build(|| build_nested_mount(pane));
            let mut runtime = mount_runtime(root, 0x47_0002);

            // Warmup (establish the ScrollArea extents + converge the width).
            warmup(&mut runtime);

            // Park the view scrolled AWAY from the newest edge so the
            // follow-tail "+ROW_HEIGHT bump on a prepend" path is the one a
            // spurious absorption would trip. Direct write (not scroll_by) so
            // the parked Y is exact + well inside the content range.
            let parked_y = 3.0 * ROW_HEIGHT;
            controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, parked_y),
            );
            // Tick once so the pane's paint-time sync runs against the parked
            // offset before the burst.
            let _ = tick_capture(&mut runtime, &[]);

            // ── Part 2 (bounded per-frame absorption): inject a BURST of GENUINE
            //    user-meaningful `signal::set` events far larger than the visible
            //    window. A SINGLE sync must absorb at most a bounded batch (visible
            //    window + small lookahead), not the whole burst.
            //
            // (Note — P4.7c Option B retired the name-denylist Part-1 arm this
            //  test originally also carried: the EventLog now classifies by
            //  EMITTING window, not trace name, so the runtime's own
            //  inspected-window `widget::paint` Events are legitimately admitted.
            //  The DevTools-window-self / unattributed exclusion is pinned by the
            //  dedicated origin-complement witnesses
            //  `p4_7c_b_eventlog_origin_complement_{filter,projection}.rs`. What
            //  remains load-bearing HERE is the bounded-absorption mechanism,
            //  which is independent of the classifier.)
            let visible_rows = (VIEWPORT.height / ROW_HEIGHT).ceil() as usize;
            // Burst size dwarfs any sane bounded batch (visible window + a small
            // lookahead is at most a few dozen rows; 600 is far beyond that).
            const BURST: u64 = 600;
            let model_before_burst = model.len();
            for i in 0..BURST {
                emit_event("signal::set", 50_000 + i, INSPECTED_WINDOW);
            }
            // ONE tick → one `sync_from_ring`.
            let _ = tick_capture(&mut runtime, &[]);
            let absorbed_one_sync = model.len() - model_before_burst;

            // A generous bound: even a visible-window + lookahead policy absorbs
            // far fewer than the whole burst. We assert strictly LESS than the
            // burst and within a small multiple of the visible window — an
            // unbounded absorb (HEAD) takes the WHOLE burst in one frame.
            let bound = (visible_rows * 4).max(64);
            assert!(
                absorbed_one_sync < BURST as usize,
                "[bug2 Arm2(c) Part 2] a single `sync_from_ring` must NOT absorb \
                 the whole {BURST}-row burst in one frame — it must be bounded to \
                 a per-frame batch (visible window + small lookahead). Absorbed \
                 {absorbed_one_sync} rows in one tick. RED at HEAD: the unbounded \
                 `for row in new_rows` absorb soaks the whole burst. AP#18: \
                 reverting Part 2 re-REDs this."
            );
            assert!(
                absorbed_one_sync <= bound,
                "[bug2 Arm2(c) Part 2] a single `sync_from_ring` must absorb at \
                 most a bounded batch (~visible window {visible_rows} + lookahead, \
                 here bound={bound}); absorbed {absorbed_one_sync}. The bounded \
                 absorption keeps a burst from ballooning content + insert-cost in \
                 one frame (and kills the latent O(n^2) per-frame storm)."
            );
        });
        // Clear the per-test DevTools-window override so it does not leak into a
        // sibling test sharing this binary's process-global state.
        openapp_devtools::__set_devtools_opened_window_raw_for_test(0);
    });
}
