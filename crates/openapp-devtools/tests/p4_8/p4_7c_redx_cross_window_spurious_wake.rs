//! **P4.7c-REDX — the DevTools window's reactive `Signal::set` spuriously
//! WAKES + ticks the INSPECTED window, flooding the shared trace ring
//! (ARCH §15.5 no-feedback-loop, the cross-window WAKE path).** INTENTIONAL RED.
//!
//! EXPECTED TO FAIL until the flameflood per-window-wake fix lands (AP#18).
//!
//! # The gap (probe-confirmed against HEAD, every file:line independently read)
//!
//! The repaint-wake flag is PROCESS-GLOBAL, not window-keyed. A DevTools-only
//! `flame_mode.set(mode)` / `selected_frame.set(None)`
//! (`crates/openapp-devtools/src/inner/panes_widget/flame_graph.rs`) pushes
//! scope-local Signals onto the SHARED signals graph.
//! `SignalRuntime::has_pending()` (`crates/openapp-signals/src/runtime.rs`) ORs
//! `pending_paint || !dirty_signals.is_empty() || any-dirty-computation` with NO
//! window attribution. `WidgetApp::about_to_wait`
//! (`crates/openapp-widget/src/app.rs`) reads that ONE global flag → returns
//! `NextWake::Soon`. The platform handler (`crates/openapp-platform/src/app.rs`)
//! pre-fix maps `Soon → for ow in self.owned_windows.values() {
//! ow.inner.request_redraw(); }` — fanning the redraw to BOTH the DevTools
//! window AND the inspected MAIN window. MAIN's `RedrawRequested → draw(MAIN) →
//! runtime.tick(MAIN)` is UNGUARDED (the DevToolsScopeGuard is window-keyed to
//! the DevTools window only), so MAIN runs a full real frame (span_enter "frame"
//! + layout/paint/accesskit spans) and every span floods the shared
//! process-global ring — even though MAIN owns ZERO dirty widgets.
//!
//! # Why the existing redx MISS this
//!
//! `p4_7c_redx_devtools_dispatch_self_capture` /
//! `p4_7_redx_event_flood_self_tracing` drive `Runtime::tick(devtools)` /
//! `Runtime::dispatch_event(devtools)` DIRECTLY — both window-keyed-guarded →
//! they add 0 for the DevTools window (correct, they pass). They NEVER pump
//! `about_to_wait` → the global `has_pending` → the all-owned-windows
//! `request_redraw` fan-out → `draw(MAIN)`/`tick(MAIN)`. That cross-window WAKE
//! path — and MAIN's resulting unguarded frame — is the leak this witness
//! covers. The existing redx MUST stay GREEN (no-regression); this is ADDITIVE.
//!
//! # The three arms (band-aid-immune — a record-suppression band-aid CANNOT
//!   satisfy arm 1's source-level `frame_spans_for_window(MAIN) == 0` claim,
//!   because a band-aid would still WAKE + TICK MAIN)
//!
//! From a quiescent two-window topology (DevTools window + inspected MAIN):
//!
//! - **(1) FLOOD GONE.** A DevTools-ONLY chip mode switch
//!   (`MouseDown@chip_rect` on the DevTools window). After the fix MAIN's
//!   per-window wake (`app.window_needs_redraw(MAIN)`) is `false`, so the
//!   production redraw decision does NOT redraw MAIN → MAIN never ticks →
//!   `frame_spans_for_window(MAIN) == 0` across [about_to_wait + the production
//!   redraw decision + draw(MAIN)] AND `main_dirty_widgets == (0,0,0)`. The
//!   source-level `frame_spans_for_window(MAIN) == 0` is what a subscriber-side
//!   filter cannot fake.
//! - **(2) INSPECTOR NOT BLINDED** (the critical anti-false-negative arm). A
//!   REAL inspected-window mutation (a `MouseDown` in MAIN that flips
//!   pseudo-state → `Runtime::mark_paint_dirty`). Post-fix the dispatch enters
//!   `WakeWindowScope::enter(MAIN)`, so that mark attributes its `pending_paint`
//!   to MAIN (`mark_pending_paint_for(MAIN)`) rather than force-waking every
//!   window through the old un-attributed global flag: MAIN's per-window wake IS
//!   `true` AND `draw(MAIN)` STILL emits a full frame attributed to MAIN
//!   (`frame_spans_for_window(MAIN) == 1`, `widget::paint > 0`).
//! - **(3) DEVTOOLS STILL PAINTS.** `draw(devtools)` after the switch still
//!   ticks its own (guarded) frame because ITS widgets are dirty — and the
//!   DevTools window's per-window wake IS `true`.
//!
//! DO NOT `#[ignore]` or delete this test. It is an honest RED ship-gate for the
//! AP#18 per-window-wake fix; `#[ignore]` would hide the live cross-window
//! flood, deletion would drop the gate.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ring-contents-witness +
//! production-wake-decision-witness;
//! mechanism=no_cross_window_spurious_wake via the production TWO-WINDOW drive
//! (install_devtools + open_devtools_window → a SECOND DevTools window; an
//! inspected Text app in WindowId::MAIN) — drives a flame mode-chip MouseDown on
//! the DevTools window, then exercises the PRODUCTION wake decision
//! (`app.about_to_wait()` + `app.window_needs_redraw(window)`) and only redraws
//! the windows it reports, reading the REAL shared trace ring
//! (with_current_subscriber): asserts ZERO `frame` SpanEnters whose window_id
//! field == MAIN after a DevTools-only switch AND main_dirty_widgets == (0,0,0)
//! AND `window_needs_redraw(MAIN) == false`; while a REAL MAIN mutation DOES
//! wake + tick MAIN (frame_spans_for_window(MAIN) == 1, widget::paint > 0) and
//! the DevTools window still paints — NOT a return-value / getter / span-fired
//! proxy.

#![forbid(unsafe_code)]

use openapp_devtools::{
    devtools_opened_window_id, install_devtools_with, open_devtools_window,
    with_current_subscriber, DevToolsConfig, FlameMode, FrameFlameGraphPane,
};
use openapp_geo::{Point, Rect, WidgetId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, Modifiers, MouseButton, NextWake, Size, WindowConfig, WindowId};
use openapp_signals::SignalRuntime;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// 600×400 — the `_inv_clusterA` / `p4_7_redx_event_flood_self_tracing` shape;
/// large enough that the DevTools window's `SplitView` lays out the flame pane
/// and its mode-bar chips.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// Center of a logical-pixel rect. Kept for the alternate chip-`MouseDown`
/// drive (arm 1 drives the pure `set_flame_mode` Signal write to isolate the
/// window-attributable signal-dirty arm; see `devtools_set_flame_mode`).
#[allow(dead_code)]
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// No-op painter over a real raster surface; we read the trace records the
/// widgets emit, not the pixels.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((600, 400), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Snapshot the shared ring length. The process-global `install_devtools`
/// OnceLock ring accumulates across the binary, so every assertion measures a
/// DELTA since this baseline.
fn ring_baseline() -> usize {
    with_current_subscriber(|sub| sub.records().count()).unwrap_or(0)
}

/// Count `frame` SpanEnter records added after `baseline` whose `window_id`
/// field == `window`. This attributes a real per-window tick to its window —
/// the source-level fact a subscriber-side filter cannot fake.
fn frame_spans_for_window(baseline: usize, window: WindowId) -> usize {
    let target = window.raw().get();
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "frame")
            .filter(|r| {
                r.fields.iter().any(|(k, v)| {
                    k == "window_id" && matches!(v, OwnedFieldValue::U64(n) if *n == target)
                })
            })
            .count()
    })
    .unwrap_or(0)
}

/// Count `widget::paint` companion Events added after `baseline` (proof a real
/// paint pass ran, not just a frame-span open).
fn widget_paint_events_since(baseline: usize) -> usize {
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .count()
    })
    .unwrap_or(0)
}

/// Drive the PRODUCTION redraw decision exactly as `OpenAppHandler::about_to_wait`
/// does on a `NextWake::Soon`: read the wake, then — for each window — consult
/// `app.window_needs_redraw(window)` and `draw()` ONLY the windows it reports.
/// Returns `(woke_main, woke_devtools)`: whether each window was redrawn.
///
/// This is the load-bearing production-path mirror: the existing redx never pump
/// this decision, so the cross-window WAKE leak slips past them. Here it is the
/// SUT. (The platform handler's `Soon` arm is
/// `for (id, ow) in owned_windows { if self.app.window_needs_redraw(id) {
/// ow.request_redraw() } }`; `request_redraw` → a later `RedrawRequested` →
/// `draw(id)`. We collapse that to a direct `draw(id)` for the windows the
/// decision selects, which is the observable production effect.)
fn production_redraw_decision(
    app: &mut WidgetApp,
    main: WindowId,
    devtools: WindowId,
) -> (bool, bool) {
    // The wake decision itself (does the loop wake at all). On a DevTools-only
    // switch this is `Soon` both before AND after the fix — the fix does NOT
    // change `about_to_wait`'s return; it window-scopes the fan-out below.
    let wake = app.about_to_wait();
    if !matches!(wake, NextWake::Soon) {
        // No wake scheduled → no window redraws.
        return (false, false);
    }
    let woke_main = app.window_needs_redraw(main);
    let woke_devtools = app.window_needs_redraw(devtools);
    if woke_main {
        let mut p = make_painter();
        app.draw(main, &mut p, VIEWPORT);
        let _ = openapp_paint::test_support::drain_test_painter(p);
    }
    if woke_devtools {
        let mut p = make_painter();
        app.draw(devtools, &mut p, VIEWPORT);
        let _ = openapp_paint::test_support::drain_test_painter(p);
    }
    (woke_main, woke_devtools)
}

/// Count `(paint_dirty, layout_dirty, total_dirty)` widgets in `window`'s arena,
/// read through the PUBLIC `arena.dirty_bits_for(id)` accessor (no internal
/// state). `total` counts a widget once if either bit is set.
fn main_dirty_widgets(app: &WidgetApp, window: WindowId) -> (usize, usize, usize) {
    let runtime = app.runtime(window).expect("runtime registered");
    let arena = runtime.arena();
    let (mut paint_d, mut layout_d, mut total) = (0usize, 0usize, 0usize);
    for raw in 1..=arena.len() as u64 {
        let Some(nz) = NonZeroU64::new(raw) else {
            continue;
        };
        let id = WidgetId::from_raw(nz);
        if let Some(bits) = arena.dirty_bits_for(id) {
            let pd = bits.paint_dirty();
            let ld = bits.layout_dirty();
            if pd {
                paint_d += 1;
            }
            if ld {
                layout_d += 1;
            }
            if pd || ld {
                total += 1;
            }
        }
    }
    (paint_d, layout_d, total)
}

/// Read mode `mode`'s painted chip `Rect` from the DevTools window's nested
/// [`FrameFlameGraphPane`] (the SINGLE SOURCE OF TRUTH the production paint +
/// hit-test share). The pane is not the window root; we locate it by downcast.
/// Kept for the alternate chip-`MouseDown` drive (arm 1 uses the pure
/// `set_flame_mode` Signal write — see `devtools_set_flame_mode`).
#[allow(dead_code)]
fn devtools_flame_chip_rect(
    app: &WidgetApp,
    window: WindowId,
    mode: FlameMode,
) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    let runtime = app.runtime(window).expect("DevTools runtime");
    let arena = runtime.arena();
    for raw in 1..=arena.len() as u64 {
        let Some(nz) = NonZeroU64::new(raw) else {
            continue;
        };
        if let Some(widget) = arena.get(WidgetId::from_raw(nz)) {
            if let Some(pane) =
                (widget as &dyn ::std::any::Any).downcast_ref::<FrameFlameGraphPane>()
            {
                let rect = pane.mode_chip_rect(mode);
                assert!(
                    rect.size.width > 0.0 && rect.size.height > 0.0,
                    "the DevTools window's FrameFlameGraphPane must have a painted \
                     mode-chip rect after warmup (got a zero rect for {mode:?})",
                );
                return rect;
            }
        }
    }
    panic!(
        "[setup] the DevTools window's arena must contain a FrameFlameGraphPane; \
         none found scanning {} ids",
        arena.len()
    );
}

/// Read the DevTools window's current flame mode (peek; no subscription edge).
fn devtools_flame_mode(app: &WidgetApp, window: WindowId) -> FlameMode {
    let runtime = app.runtime(window).expect("DevTools runtime");
    let arena = runtime.arena();
    for raw in 1..=arena.len() as u64 {
        let Some(nz) = NonZeroU64::new(raw) else {
            continue;
        };
        if let Some(widget) = arena.get(WidgetId::from_raw(nz)) {
            if let Some(pane) =
                (widget as &dyn ::std::any::Any).downcast_ref::<FrameFlameGraphPane>()
            {
                return pane.flame_mode();
            }
        }
    }
    panic!("FrameFlameGraphPane not found in DevTools window arena");
}

/// Drive the DevTools window's `set_flame_mode(mode)` directly on its nested
/// [`FrameFlameGraphPane`] — the EXACT cross-window leak the root cause names:
/// `flame_mode.set(mode)` (+ `selected_frame.set(None)`), a SCOPE-LOCAL
/// `Signal::set` whose widget subscribers live in the DevTools window's arena
/// ONLY (`flame_graph.rs:314-319`).
///
/// We drive THIS (not a mode-chip `MouseDown`) for arm 1 ON PURPOSE: a
/// `MouseDown` ALSO flips the chip's PRESS pseudo-state, which routes through
/// `Runtime::mark_paint_dirty → mark_pending_paint_for` — a SECOND owed paint,
/// attributed (under `dispatch_event`'s `WakeWindowScope`) to the DevTools
/// window. That would conflate the pseudo-state paint with the signal-dirty
/// write we want to measure. Driving the pure `set_flame_mode` Signal write
/// isolates the WINDOW-ATTRIBUTABLE signal-dirty arm — the arm the fix
/// window-scopes — so arm 1 measures exactly the leak the
/// fix closes, not the orthogonal (and correctly global) pseudo-state wake.
fn devtools_set_flame_mode(app: &WidgetApp, window: WindowId, mode: FlameMode) {
    let runtime = app.runtime(window).expect("DevTools runtime");
    let arena = runtime.arena();
    for raw in 1..=arena.len() as u64 {
        let Some(nz) = NonZeroU64::new(raw) else {
            continue;
        };
        if let Some(widget) = arena.get(WidgetId::from_raw(nz)) {
            if let Some(pane) =
                (widget as &dyn ::std::any::Any).downcast_ref::<FrameFlameGraphPane>()
            {
                pane.set_flame_mode(mode);
                return;
            }
        }
    }
    panic!("FrameFlameGraphPane not found in DevTools window arena");
}

/// Build the production TWO-WINDOW topology: MAIN hosts a plain INSPECTED `Text`
/// widget; the SECOND window is a real DevTools window (`DevToolsRoot`) opened
/// via the production `open_devtools_window` path with
/// `devtools_opened_window_id()` set to it. Mirrors
/// `p4_7c_redx_devtools_dispatch_self_capture::build_two_window_inspector`.
fn build_two_window_inspector() -> (WidgetApp, WindowId, WindowId) {
    openapp_platform::window::take_open_window_request_count_for_test_support();
    let _dispatcher = install_production_dispatcher_for_test_support();

    let inspected = || WidgetApp::root(openapp_widgets::text("inspected app body"));
    let mut app = WidgetApp::new(inspected).with_per_window_body(
        |_id: WindowId| -> Box<dyn openapp_widget::Widget> {
            openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
        },
    );

    let handle = install_devtools_with(DevToolsConfig::default());
    open_devtools_window(handle, app.primary_window())
        .expect("open_devtools_window must succeed under the prod dispatcher");
    let devtools_window = devtools_opened_window_id()
        .expect("devtools_opened_window_id() is Some after a successful open_devtools_window");
    assert_ne!(
        devtools_window,
        WindowId::MAIN,
        "the DevTools window must be a SECOND window, distinct from the inspected MAIN window",
    );

    let h = empty_window_handle_for_test_support(devtools_window);
    app.window_created(devtools_window, &WindowConfig::default(), &h);
    assert!(
        app.runtime(devtools_window).is_some(),
        "window_created must register the secondary DevTools window's runtime",
    );

    // Warmup paint per window so WidgetBounds / the flame mode-chip rects exist.
    let mut painter = make_painter();
    app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
    app.draw(devtools_window, &mut painter, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(painter);

    (app, WindowId::MAIN, devtools_window)
}

/// Quiesce both windows by pumping the PRODUCTION wake decision until it
/// settles to `Idle` and no widget is dirty — a clean pre-condition for the
/// three arms.
///
/// A bare draw-loop is NOT enough here: the inspected app + the DevTools window
/// each paint into the SHARED trace ring, advancing the DevTools ring-wake
/// activity epoch. `WidgetApp::about_to_wait` polls that epoch
/// (`poll_devtools_ring_wake`) and returns `Soon` (waking ONLY the DevTools
/// window) for one coalesced frame whenever it moved since the last poll. So a
/// settled `Idle` is reached only by ALSO calling `about_to_wait` each round —
/// which consumes the epoch — and draining the window it selects, exactly as
/// the real event loop does. We loop until `about_to_wait` reports `Idle`
/// (bounded so a genuine non-settling bug fails loudly instead of hanging).
fn quiesce(app: &mut WidgetApp, main: WindowId, devtools: WindowId) {
    // The canonical clock owner keeps deterministic deadline stepping and
    // restores the outer lifetime.
    let clock = openapp_platform::clock_scope::ClockOwner::new();
    // Each mounted one-shot can require a deadline step and its hiding paint.
    // The real workspace mounts twelve scroll surfaces; the old fixed sixteen
    // rounds stopped before their distinct deadlines had all been serviced.
    // Keep sixteen additional rounds for coalescing; a rearming source remains
    // bounded and must still reach the exact Idle precondition below.
    let timer_count: usize = [main, devtools]
        .into_iter()
        .map(|window| {
            app.runtime(window)
                .unwrap()
                .interval_registry_len_for_test()
        })
        .sum();
    for _ in 0..(16 + 2 * timer_count) {
        // Drain any window the production decision currently selects (mirrors
        // the about_to_wait → window_needs_redraw → draw fan-out), then re-read
        // the wake. The DevTools ring-wake epoch is consumed by about_to_wait.
        let _ = production_redraw_decision(app, main, devtools);
        let wake = app.about_to_wait();
        if wake.is_idle() {
            return;
        }
        if let Some(deadline) = wake.deadline() {
            // ScrollArea's mount flash has a real, self-disabling hide
            // timer. Service its deadline like the event loop does; a
            // tight poll loop cannot make wall time reach that deadline.
            // Keep the bounded Idle demand so a timer which keeps
            // rearming still fails rather than masquerading as quiescent.
            let delta = deadline.saturating_duration_since(openapp_platform::clock::now());
            clock.set(deadline);
            app.advance_animations(delta);
            app.advance_intervals(deadline);
        }
    }
    panic!(
        "[setup] the two-window topology never settled to NextWake::Idle within \
         the bounded quiesce loop — a non-coalescing wake source is re-arming \
         every frame (last wake = {:?})",
        app.about_to_wait()
    );
}

// ════════════════════════════════════════════════════════════════════════
//  The witness — three arms in ONE test (process-per-test under nextest so
//  the shared ring / process-global DEVTOOLS_OPENED_WINDOW_ID is clean).
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** A DevTools-only flame-mode switch must NOT wake + tick the
/// inspected MAIN window (arm 1); a REAL MAIN mutation MUST still wake + tick
/// MAIN (arm 2); the DevTools window still paints (arm 3).
///
/// RED at HEAD because pre-fix `about_to_wait → Soon` fans `request_redraw` to
/// EVERY owned window, so the DevTools-only switch wakes MAIN, which ticks a
/// full unguarded frame: `frame_spans_for_window(MAIN) > 0` (the flood). GREEN
/// when the per-window-wake fix lands: `window_needs_redraw(MAIN) == false` on a
/// DevTools-only switch, so MAIN is never redrawn and never ticks.
#[test]
fn devtools_only_signal_set_does_not_spuriously_wake_inspected_window() {
    on_main(|| {
        let (mut app, main, devtools) = build_two_window_inspector();

        // ── Quiesce to a clean baseline: about_to_wait() == Idle,
        // has_pending() == false, MAIN owns no dirty widgets. ──
        quiesce(&mut app, main, devtools);
        let quiescent_wake = app.about_to_wait();
        let quiescent_pending = SignalRuntime::has_pending();
        let quiescent_main_dirty = main_dirty_widgets(&app, main);
        eprintln!(
            "WITNESS QUIESCENT wake={quiescent_wake:?} has_pending={quiescent_pending} \
             main_dirty_widgets={quiescent_main_dirty:?}"
        );
        assert!(
            matches!(quiescent_wake, NextWake::Idle),
            "[setup] from a quiesced two-window topology about_to_wait() must be \
             Idle (got {quiescent_wake:?}); the arms below measure the wake CAUSED \
             by the DevTools-only switch, so the pre-state must be quiet"
        );
        assert!(
            !quiescent_pending,
            "[setup] has_pending() must be false after quiesce (got true)"
        );
        assert_eq!(
            quiescent_main_dirty,
            (0, 0, 0),
            "[setup] the inspected MAIN window must own zero dirty widgets when \
             quiescent (got {quiescent_main_dirty:?})"
        );

        // ════════════════════════════════════════════════════════════════
        // ARM 1 — FLOOD GONE: a DevTools-ONLY chip mode switch must NOT wake
        //         or tick the inspected MAIN window.
        // ════════════════════════════════════════════════════════════════

        // Drive the DevTools window's set_flame_mode DIRECTLY (Recent → Worst).
        // This runs flame_mode.set(Worst) + selected_frame.set(None) — scope-local
        // Signals whose subscribers live in the DevTools window's arena ONLY. We
        // drive the pure Signal::set (NOT a mode-chip MouseDown) so arm 1 isolates
        // the WINDOW-ATTRIBUTABLE signal-dirty arm the fix scopes, NOT the chip's
        // PRESS pseudo-state which adds a second owed paint (now attributed to the
        // DevTools window via WakeWindowScope, not broadcast to every window). See
        // `devtools_set_flame_mode`.
        devtools_set_flame_mode(&app, devtools, FlameMode::Worst);
        eprintln!(
            "WITNESS ARM1 set_flame_mode new_mode={:?} \
             has_pending_after_switch={} has_pending_paint_after_switch={}",
            devtools_flame_mode(&app, devtools),
            SignalRuntime::has_pending(),
            SignalRuntime::has_pending_paint(),
        );
        assert_eq!(
            devtools_flame_mode(&app, devtools),
            FlameMode::Worst,
            "[setup] set_flame_mode must flip flame_mode to Worst (proof the \
             Signal::set fired — the write whose cross-window wake we measure)"
        );

        // The DevTools-only write IS pending work (has_pending true → about_to_wait
        // Soon). The question the fix answers: does MAIN get woken by it?
        let main_wake_after_switch = app.window_needs_redraw(main);
        let devtools_wake_after_switch = app.window_needs_redraw(devtools);
        eprintln!(
            "WITNESS ARM1 window_needs_redraw: MAIN={main_wake_after_switch} \
             DEVTOOLS={devtools_wake_after_switch}"
        );

        // Drive the PRODUCTION redraw decision (about_to_wait + per-window
        // window_needs_redraw + draw only the selected windows). Baseline the
        // ring across the WHOLE decision so any MAIN frame span is captured.
        let base_arm1 = ring_baseline();
        let (woke_main, woke_devtools) = production_redraw_decision(&mut app, main, devtools);
        let main_frames_arm1 = frame_spans_for_window(base_arm1, main);
        let main_paints_arm1 = widget_paint_events_since(base_arm1);
        let main_dirty_arm1 = main_dirty_widgets(&app, main);
        eprintln!(
            "WITNESS ARM1 production_redraw_decision: woke_main={woke_main} \
             woke_devtools={woke_devtools} main_frame_spans={main_frames_arm1} \
             main_widget_paint_events={main_paints_arm1} main_dirty_widgets={main_dirty_arm1:?}"
        );

        // ── The band-aid-immune BINDING assertions (RED without the fix). ──
        // A subscriber-side record FILTER cannot satisfy these: arm 1 asserts at
        // the SOURCE (MAIN is never woken → never ticks → emits no frame span),
        // not at the displayed/read side.
        assert!(
            !woke_main,
            "FLAMEFLOOD per-window-wake BINDING: after a DevTools-ONLY flame-mode \
             switch, the inspected MAIN window must NOT be selected for redraw — \
             `app.window_needs_redraw(MAIN)` returned {woke_main}. The DevTools \
             write (flame_mode.set) propagates ONLY to the DevTools window's arena, \
             so MAIN owns no dirty widgets and owes no frame. Pre-fix the global \
             `has_pending()` → `NextWake::Soon` fans request_redraw to EVERY owned \
             window, waking MAIN spuriously. The fix window-scopes the fan-out via \
             `App::window_needs_redraw`."
        );
        assert_eq!(
            main_frames_arm1,
            0,
            "FLAMEFLOOD (source-level, band-aid-immune): a DevTools-only switch \
             must add ZERO `frame` SpanEnters attributed to MAIN (window_id == {}). \
             Got {main_frames_arm1}. A subscriber-side filter CANNOT satisfy this — \
             it would still WAKE + TICK MAIN, emitting the frame span. Only stopping \
             MAIN's wake at the source (window_needs_redraw(MAIN) == false) drops it.",
            main.raw().get(),
        );
        assert_eq!(
            main_paints_arm1, 0,
            "FLAMEFLOOD: a DevTools-only switch must drive ZERO `widget::paint` \
             events (got {main_paints_arm1}) — MAIN's paint pass must not run."
        );
        assert_eq!(
            main_dirty_arm1,
            (0, 0, 0),
            "FLAMEFLOOD: a DevTools-only switch must leave MAIN's arena with zero \
             dirty widgets (got {main_dirty_arm1:?}); the write targets the DevTools \
             window's pane widgets only."
        );

        // ════════════════════════════════════════════════════════════════
        // ARM 3 — DEVTOOLS STILL PAINTS: the DevTools window owns the dirty
        //         flame pane, so IT is woken + its own (guarded) frame ticks.
        // ════════════════════════════════════════════════════════════════
        assert!(
            woke_devtools,
            "FLAMEFLOOD (no-over-correction): the DevTools window's OWN flame-mode \
             write must still wake the DevTools window — `window_needs_redraw(\
             DEVTOOLS)` returned {woke_devtools}. The fix must window-scope the wake \
             WITHOUT starving the window that actually owes the frame, else the \
             inspector would freeze on its own interaction."
        );

        // ════════════════════════════════════════════════════════════════
        // ARM 2 — INSPECTOR NOT BLINDED (anti-false-negative): a REAL MAIN
        //         mutation MUST still wake + tick MAIN with a full frame.
        // ════════════════════════════════════════════════════════════════

        // Quiesce again, then drive a REAL inspected-window event: a MAIN
        // MouseDown flips pseudo-state (HOVER/ACTIVE) → Runtime::mark_paint_dirty.
        // `dispatch_event` runs this under `WakeWindowScope::enter(MAIN)`, so the
        // mark attributes its pending_paint to MAIN (`mark_pending_paint_for(MAIN)`)
        // — the per-window pseudo-state channel a naive per-window-only gate could
        // wrongly drop. The witness pins that MAIN is NOT blinded to it.
        quiesce(&mut app, main, devtools);
        let pre_real_main_wake = app.window_needs_redraw(main);
        let pre_real_pending = SignalRuntime::has_pending();
        eprintln!(
            "WITNESS ARM2 pre-real-mutation: window_needs_redraw(MAIN)={pre_real_main_wake} \
             has_pending={pre_real_pending}"
        );

        let _ = app.on_event(main, &{
            let __w606_input_0 = 40.0;
            let __w606_input_1 = 40.0;
            let x: f32 = __w606_input_0;
            let y: f32 = __w606_input_1;

            openapp_platform::input_recipe::MouseDown {
                pos: Point::new(x, y),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        let real_main_wake = app.window_needs_redraw(main);
        let real_pending = SignalRuntime::has_pending();
        eprintln!(
            "WITNESS ARM2 after-real-MAIN-mutation: window_needs_redraw(MAIN)={real_main_wake} \
             has_pending={real_pending}"
        );

        // MAIN must now owe a frame.
        assert!(
            real_main_wake,
            "FLAMEFLOOD anti-false-negative (the CRITICAL arm): a REAL inspected-MAIN \
             pointer event (a MouseDown flipping pseudo-state → mark_paint_dirty) \
             MUST mark MAIN as needing a redraw — `window_needs_redraw(MAIN)` \
             returned {real_main_wake}. dispatch_event attributes that paint to \
             MAIN via WakeWindowScope (`mark_pending_paint_for(MAIN)`), so MAIN's \
             OWN attributed pending_paint wakes MAIN — without re-waking the \
             DevTools window. If the fix dropped this per-window pseudo-state \
             channel the inspector would go BLIND to real MAIN hover/press/focus \
             frames — a worse defect than the flood."
        );

        // And draw(MAIN) must emit a real frame attributed to MAIN.
        let base_arm2 = ring_baseline();
        {
            let mut p = make_painter();
            app.draw(main, &mut p, VIEWPORT);
            let _ = openapp_paint::test_support::drain_test_painter(p);
        }
        let main_frames_arm2 = frame_spans_for_window(base_arm2, main);
        let main_paints_arm2 = widget_paint_events_since(base_arm2);
        eprintln!(
            "WITNESS ARM2 draw(MAIN)_after_real_mutation: main_frame_spans={main_frames_arm2} \
             main_widget_paint_events={main_paints_arm2}"
        );
        assert_eq!(
            main_frames_arm2,
            1,
            "FLAMEFLOOD anti-false-negative: after a REAL MAIN mutation, draw(MAIN) \
             must emit exactly ONE `frame` SpanEnter attributed to MAIN (window_id \
             == {}); got {main_frames_arm2}. The inspector must observe the real \
             inspected-program frame.",
            main.raw().get(),
        );
        assert!(
            main_paints_arm2 > 0,
            "FLAMEFLOOD anti-false-negative: after a REAL MAIN mutation, draw(MAIN) \
             must run a full paint pass — `widget::paint` events > 0 (got \
             {main_paints_arm2})."
        );
    });
}
