//! **P4.7c-REDX — the DevTools window self-captures its OWN event dispatch
//! into the shared trace ring (ARCH §15.5 no-feedback-loop, PRODUCER-side
//! dispatch path).** INTENTIONAL RED.
//!
//! EXPECTED TO FAIL until the producer-side **dispatch** guard lands (AP#18).
//!
//! # The gap (cold-read confirmed against HEAD `f0030406`)
//!
//! The §15.5 no-feedback-loop suppression is a kind-agnostic *source drop* in
//! `crates/openapp-trace/src/subscriber.rs:387-389`
//! (`if DEVTOOLS_SUPPRESS_DEPTH > 0 { return; }`), armed by a single
//! [`openapp_trace::DevToolsScopeGuard`] that the runtime takes ONLY at the
//! top of [`Runtime::tick`] (`crates/openapp-widget/src/runtime.rs:6992-6995`,
//! keyed on `devtools_window_predicate(self.window_id)` ==
//! `devtools_opened_window_id() == Some(window_id)`).
//!
//! That predicate FIRES correctly for the DevTools window (the CONTROL below —
//! a guarded `app.draw(devtools) -> Runtime::tick` — adds ZERO ring records).
//! BUT production pointer/key events do NOT flow through `tick`: they flow
//! through `Runtime::dispatch_event` / `dispatch_event_inner`
//! (`runtime.rs:3242` / `runtime.rs:3272`), reached via `WidgetApp::on_event`
//! (`crates/openapp-widget/src/app.rs:1288-1290`) — ENTIRELY OUTSIDE any
//! `DevToolsScopeGuard`. (`tick` is reached separately, via `App::draw` with an
//! EMPTY events slice — `app.rs:1445`.) So every trace record the DevTools
//! window emits while handling its OWN events (mode-chip clicks, hover, key
//! routing) leaks un-suppressed into the shared global 10k ring — the very ring
//! the inspector reads and renders as "N events captured".
//!
//! # What HEAD measures (this two-window topology, confirmed)
//!
//! Production topology: `install_devtools_with` + `open_devtools_window` so
//! `devtools_opened_window_id() == Some(WindowId(2))`; an inspected `Text` body
//! in `WindowId::MAIN`; a real `DevToolsRoot` mounted on window 2; one warmup
//! `app.draw(devtools)` so the flame mode-chip rects exist. Then ONE flame
//! mode-chip `MouseDown` driven through the PRODUCTION entry
//! `app.on_event(devtools, &MouseDown)`:
//!
//! - adds a `runtime::dispatch_event` Event whose `window_id` field == 2,
//! - adds an `event::dispatch` SpanEnter (carrying `pos_x`/`pos_y`) +
//!   `::capture`/`::target`/`::bubble` + several `widget::handle` spans +
//!   `runtime::mark_paint_dirty`,
//! - adds the `set_flame_mode` `signal::set` record(s) (the 2nd leak kind),
//! - bumps `current_subscriber_len()` ("N events captured") by the full delta,
//! - and [`panes::HitTestReplay`] then surfaces the self-click as a pointer
//!   dispatch whose `click_point` is the chip center.
//!
//! The CONTROL `app.draw(devtools) -> tick` adds 0 (guarded). NON-VACUITY:
//! `app.on_event(WindowId::MAIN, &MouseDown)` DOES add a `runtime::dispatch_event`
//! Event with `window_id == 1` — suppression is window-SPECIFIC, not a blanket
//! drop.
//!
//! # Why these are RED at HEAD
//!
//! The DevTools window's `dispatch_event` is UNGUARDED, so its self-records
//! reach the ring: the leak/exclusion assertions below FAIL at the genuine
//! downstream ring/pane assertion (they read REAL ring contents via
//! `with_current_subscriber`, key on the `window_id` FIELD / pane query
//! results, never a bare count). The non-vacuity control (#4) is GREEN at HEAD
//! by design — it pins window-specificity so the fix can't regress to a blanket
//! drop.
//!
//! # The fix (AP#18) + revert-replay
//!
//! Also take a `DevToolsScopeGuard` keyed on
//! `devtools_opened_window_id() == Some(self.window_id)` around
//! `Runtime::dispatch_event` / `dispatch_event_inner` (mirroring the
//! `tick` guard at `runtime.rs:6992-6995`). Adding that guard GREENS the four
//! leak/exclusion tests (the DevTools window's own dispatch records never reach
//! the ring) while the non-vacuity control stays GREEN. Reverting the dispatch
//! guard re-REDs them. The control (#4) is invariant under both.
//!
//! DO NOT `#[ignore]` or delete these tests. They are an honest RED ship-gate
//! for the AP#18 producer-side dispatch guard; an `#[ignore]` would hide the
//! live leak, and deletion would drop the gate.
//!
//! SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ring-contents-witness;
//! mechanism=no_devtools_self_dispatch_in_shared_ring via the production
//! TWO-WINDOW drive (install_devtools + open_devtools_window -> a SECOND
//! DevTools window; an inspected Text app in WindowId::MAIN) — drives a flame
//! mode-chip MouseDown through the PRODUCTION `app.on_event(devtools, ..)`
//! entry and reads the REAL shared trace ring (with_current_subscriber):
//! asserts ZERO `runtime::dispatch_event` Events whose window_id field ==
//! devtools_opened_window_id() AND ZERO `event::dispatch` SpanEnters AND ZERO
//! `signal::set` added after baseline, that `current_subscriber_len()` does not
//! grow, and that HitTestReplay / SignalGraph / SignalBacktrace EXCLUDE the
//! self-dispatch — while the INSPECTED MAIN dispatch IS present (window-specific
//! suppression, ARCH §15.5 no-feedback-loop BINDING keyed on
//! devtools_opened_window_id, NOT root widget type) — NOT a return-value /
//! getter / span-fired proxy.

#![forbid(unsafe_code)]

use openapp_devtools::{
    devtools_opened_window_id, install_devtools_with, open_devtools_window, panes,
    with_current_subscriber, DevToolsConfig, FlameMode, FrameFlameGraphPane,
};
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, EventResult, Modifiers, MouseButton, WindowConfig, WindowId};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Viewport for the warmup draws + the inspected MAIN window. 600×400 is the
/// `_inv_clusterA` / `p4_7_redx_event_flood_self_tracing` shape; large enough
/// that the SECONDARY DevTools window's `SplitView` lays out the flame pane and
/// its mode-bar chips.
const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// The user-selectable flame-graph view modes in chip order (Worst | Aggregate |
/// Timeline) — the mode-bar selector each click flips via `set_flame_mode`.
/// `Recent` was removed from the bar (it re-rendered the newest frame every
/// paint, flashing under load); it survives only as a programmatic `FlameMode`
/// variant, not a chip.
const ALL_MODES: [FlameMode; 3] = [FlameMode::Worst, FlameMode::Aggregate, FlameMode::Timeline];

/// Center of a logical-pixel rect.
fn rect_center(r: Rect) -> (f32, f32) {
    (
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

/// Build a no-op painter over a real raster surface so the DevTools / inspected
/// widgets can paint; we read the trace records they emit, not the pixels.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((600, 400), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Snapshot the shared ring length (records seen so far across the binary). The
/// process-global `install_devtools` OnceLock ring accumulates across every
/// test in the binary, so every assertion measures a DELTA since this baseline.
fn ring_baseline() -> usize {
    with_current_subscriber(|sub| sub.records().count()).unwrap_or(0)
}

/// Build the production TWO-WINDOW topology and return `(app, main_window,
/// devtools_window)`. MAIN hosts a plain INSPECTED `Text` widget; the SECONDARY
/// window is a real DevTools window (`DevToolsRoot`) opened via the production
/// `open_devtools_window` path with `devtools_opened_window_id()` set to it.
///
/// One warmup paint per window runs here so the flame pane's
/// `last_painted_bounds` (hence its mode-chip rects) and the inspected app's
/// geometry exist; callers snapshot the ring baseline AFTER this returns so the
/// warmup self-paints do not skew the measured dispatch.
///
/// Mirrors `p4_7_redx_event_flood_self_tracing::build_two_window_inspector` and
/// the `_inv_clusterA` investigation harness verbatim — the canonical pattern
/// for a two-window prod topology with `devtools_opened_window_id()` set.
fn build_two_window_inspector() -> (WidgetApp, WindowId, WindowId) {
    // Production dispatcher so `open_devtools_window` -> `WindowHandle::open`
    // allocates a real secondary WindowId (instead of `RuntimeUnavailable`).
    openapp_platform::window::take_open_window_request_count_for_test_support();
    let _dispatcher = install_production_dispatcher_for_test_support();

    // INSPECTED MAIN body = a plain Text widget; the per-window factory mounts a
    // real DevToolsRoot for the SECOND window.
    let inspected = || WidgetApp::root(openapp_widgets::text("inspected app body"));
    let mut app = WidgetApp::new(inspected).with_per_window_body(
        |_id: WindowId| -> Box<dyn openapp_widget::Widget> {
            openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
        },
    );

    // Install DevTools + open the SECOND (DevTools) window through the
    // production path. `open_devtools_window` -> `WindowHandle::open` (under the
    // production dispatcher) allocates a secondary WindowId and sets
    // `DEVTOOLS_OPENED_WINDOW_ID` -> `devtools_opened_window_id()`.
    //
    // PROCESS-GLOBAL note: `DEVTOOLS_OPENED_WINDOW_ID` + the `install_devtools`
    // OnceLock are process-global first-write-wins. Every test fn routes onto
    // the SAME singleton worker thread (`common::on_main`), so the FIRST fn to
    // run sets the opened id permanently; later fns' `open_devtools_window` is
    // an idempotent no-op. We read `devtools_opened_window_id()` and register
    // THIS fresh `WidgetApp`'s runtime for that id directly below.
    let handle = install_devtools_with(DevToolsConfig::default());
    open_devtools_window(handle, openapp_platform::WindowId::MAIN)
        .expect("open_devtools_window must succeed under the prod dispatcher");
    let devtools_window = devtools_opened_window_id()
        .expect("devtools_opened_window_id() is Some after a successful open_devtools_window");
    assert_ne!(
        devtools_window,
        WindowId::MAIN,
        "the DevTools window must be a SECOND window, distinct from the inspected MAIN window",
    );

    // Materialize the secondary window's per-window runtime + DevToolsRoot body
    // exactly as production does on the next `about_to_wait` tick.
    // `window_created` is idempotent: it allocates the runtime + invokes the
    // per-window-body factory on first registration.
    let h = empty_window_handle_for_test_support(devtools_window);
    app.window_created(devtools_window, &WindowConfig::default(), &h);
    assert!(
        app.runtime(devtools_window).is_some(),
        "window_created must register the secondary DevTools window's runtime",
    );
    // p7-3-01b: guard scoped to the closure — the type name is `&'static`,
    // so nothing borrows the arena past the `}`. Assertion unchanged.
    let devtools_root_is_mounted = app
        .runtime(devtools_window)
        .map(|rt| {
            let arena = rt.arena();
            // The factory mounts the shell inside its instrument palette: the
            // root is the palette scope, the shell its child.
            rt.root()
                .and_then(|root| {
                    let mut children = Vec::new();
                    arena.get(root)?.children(&mut children);
                    children.first().and_then(|shell| arena.get(*shell))
                })
                .map(|w| w.type_name())
                == Some("DevToolsRoot")
        })
        .unwrap_or(false);
    assert!(
        devtools_root_is_mounted,
        "the secondary DevTools window's runtime must root a DevToolsRoot \
         (mounted by the per-window-body factory in window_created)",
    );

    // Warmup paint per window so WidgetBounds / the flame mode-chip rects exist.
    let mut painter = make_painter();
    app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
    app.draw(devtools_window, &mut painter, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(painter);

    (app, WindowId::MAIN, devtools_window)
}

/// Read mode `mode`'s painted chip `Rect` from the SECONDARY DevTools window's
/// nested [`FrameFlameGraphPane`], resolved against its `last_painted_bounds`
/// (the SINGLE SOURCE OF TRUTH `compute_mode_chip_rect` the production paint +
/// `Widget::handle` hit-test share). We scan `window`'s arena ids 1..=len
/// and downcast — the flame pane is NOT the window root (it is one of the five
/// `SplitView` regions), so we locate it by type. Reading the LIVE painted rect
/// (rather than a hardcoded coordinate) makes the click land on the EXACT chip
/// the production hit-test resolves against, regardless of the pane's
/// `SplitView` placement.
fn devtools_flame_chip_rect(app: &WidgetApp, window: WindowId, mode: FlameMode) -> Rect {
    let runtime = app
        .runtime(window)
        .expect("the DevTools window has a registered runtime");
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
                     mode-chip rect after warmup (got a zero rect for {mode:?}); the \
                     two-window builder warmup-draws the DevTools window so \
                     last_painted_bounds is populated",
                );
                return crate::common::flame_native::local_rect_in(app, window, rect);
            }
        }
    }
    panic!(
        "[setup] the SECONDARY DevTools window's arena must contain a \
         FrameFlameGraphPane (the §15.5 flame pane mounted by DevToolsRoot's \
         SplitView); none found scanning {} ids",
        arena.len()
    );
}

/// Read the current `flame_mode` of the SECONDARY DevTools window's nested
/// [`FrameFlameGraphPane`] (peek; no subscription edge). Used to confirm a chip
/// click genuinely reached the production `Widget::handle` (so the RED
/// reason is a real leaked self-dispatch, not a mis-routed no-op click).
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

/// Count `runtime::dispatch_event` Events added after `baseline` whose
/// `window_id` field == `window.raw().get()`. Keying on the FIELD (not a bare
/// ring-length delta) is the band-aid guard: a fix that merely filters the
/// DISPLAYED count, or drops some other record kind, cannot satisfy it — the
/// window-attributed dispatch Event must actually be absent from the ring.
fn dispatch_events_for_window(baseline: usize, window: WindowId) -> usize {
    let target = window.raw().get();
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "runtime::dispatch_event")
            .filter(|r| {
                r.fields.iter().any(|(k, v)| {
                    k == "window_id" && matches!(v, OwnedFieldValue::U64(n) if *n == target)
                })
            })
            .count()
    })
    .unwrap_or(0)
}

/// Count `event::dispatch` SpanEnter records added after `baseline`. In this
/// two-window topology only the driven window emits dispatch records between a
/// pre-drive baseline and the post-drive readback (each `app.on_event(window,..)`
/// dispatches exactly that window's runtime), so an `event::dispatch` SpanEnter
/// in a DevTools-only batch is the inspector tracing its OWN pointer routing.
fn event_dispatch_spanenters(baseline: usize) -> usize {
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "event::dispatch")
            .count()
    })
    .unwrap_or(0)
}

/// Count `signal::set` Events added after `baseline`. The inspected MAIN body is
/// a `Text` widget that writes NO signal on a click (confirmed: a MAIN
/// `MouseDown` adds zero `signal::set`), so a `signal::set` appearing in a
/// DevTools-self-click batch is the DevTools window's OWN `set_flame_mode`
/// write — the 2nd leak kind. Returns the count + the written `signal` ids.
fn signal_sets_since(baseline: usize) -> (usize, Vec<u64>) {
    with_current_subscriber(|sub| {
        let mut ids = Vec::new();
        let count = sub
            .records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "signal::set")
            .map(|r| {
                if let Some(id) = r.fields.iter().find_map(|(k, v)| {
                    if k == "signal" {
                        if let OwnedFieldValue::U64(n) = v {
                            return Some(*n);
                        }
                    }
                    None
                }) {
                    ids.push(id);
                }
            })
            .count();
        (count, ids)
    })
    .unwrap_or((0, Vec::new()))
}

// ════════════════════════════════════════════════════════════════════════
//  Test 1 — the DevTools window's OWN event dispatch adds ZERO records.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** Drive a flame mode-chip `MouseDown` through the PRODUCTION
/// entry `app.on_event(devtools, ..)` and assert the shared ring gains ZERO
/// `runtime::dispatch_event` Events whose `window_id` field ==
/// `devtools_opened_window_id()` AND ZERO `event::dispatch` SpanEnters.
///
/// RED because the DevTools window's `dispatch_event` is UNGUARDED
/// (`runtime.rs:3242/3272` vs the `tick` guard `runtime.rs:6992-6995`), so the
/// self-dispatch leaks (HEAD: 1 window-2 dispatch Event + 1 `event::dispatch`
/// SpanEnter). GREEN when the AP#18 producer-side dispatch guard lands.
#[test]
fn devtools_window_own_event_dispatch_adds_zero_records_to_shared_ring() {
    on_main(|| {
        let (mut app, _main, devtools) = build_two_window_inspector();

        // Click the EXACT painted Worst-chip rect (read from the live pane) so
        // the dispatch genuinely reaches the DevTools window's production
        // Widget::handle (it flips flame_mode -> Worst).
        let (cx, cy) = rect_center(devtools_flame_chip_rect(&app, devtools, FlameMode::Worst));

        let baseline = ring_baseline();
        let result = app.on_event(devtools, &{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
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

        // The click must REACH DevToolsRoot's flame pane at HEAD (else the RED
        // reason would be a mis-route, not the live leak). The mode-chip arm
        // returns Handled and flips flame_mode.
        assert_eq!(
            result,
            EventResult::Handled,
            "[setup] the flame mode-chip MouseDown at ({cx},{cy}) must be Handled \
             by the DevTools window's FrameFlameGraphPane (the mode-chip arm in \
             Widget::handle); if Ignored the RED reason would be a mis-route \
             rather than the live unguarded-dispatch leak"
        );
        assert_eq!(
            devtools_flame_mode(&app, devtools),
            FlameMode::Worst,
            "[setup] the chip click must have flipped flame_mode to Worst (proof \
             the production handler ran and so EMITTED its self-dispatch records)"
        );

        let dispatch_for_devtools = dispatch_events_for_window(baseline, devtools);
        let event_dispatch_spans = event_dispatch_spanenters(baseline);

        // ── The band-aid-immune BINDING assertion (RED without the fix). ──
        assert_eq!(
            dispatch_for_devtools,
            0,
            "ARCH §15.5 no-feedback-loop BINDING (producer-side dispatch path): \
             the DevTools window (devtools_opened_window_id() == {devtools:?}) must \
             NOT capture its OWN event dispatch into the shared trace ring. After \
             one flame mode-chip MouseDown driven through the PRODUCTION \
             `app.on_event(devtools, ..)` entry, the ring holds \
             {dispatch_for_devtools} `runtime::dispatch_event` Event(s) whose \
             window_id field == {} — the inspector tracing its OWN dispatch. The \
             gap: `Runtime::dispatch_event`/`dispatch_event_inner` \
             (runtime.rs:3242/3272) take NO DevToolsScopeGuard, unlike the `tick` \
             guard (runtime.rs:6992-6995). The AP#18 fix mirrors the tick guard \
             around the dispatch path (keyed on \
             devtools_opened_window_id()==Some(self.window_id)).",
            devtools.raw().get(),
        );
        assert_eq!(
            event_dispatch_spans, 0,
            "ARCH §15.5: the DevTools window's own pointer routing must not reach \
             the ring. The DevTools self-dispatch added {event_dispatch_spans} \
             `event::dispatch` SpanEnter(s) (carrying pos_x/pos_y) — the §15.5 \
             'where was the click' span for the inspector's OWN click. GREEN when \
             the producer-side dispatch guard suppresses the whole dispatch body."
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 2 — the displayed "N events captured" count must not grow on a
//           DevTools self-click.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** `current_subscriber_len()` is the exact accessor the
/// DevTools window paints as "N events captured" (`window_widget.rs:764`).
/// Self-clicking the inspector's OWN mode chips (across the three selectable
/// modes Worst/Aggregate/Timeline) must NOT bump that count. Paired with the
/// ring-record assertion so
/// it cannot be band-aided by filtering only the displayed number: BOTH the
/// displayed count AND the underlying window-attributed dispatch records must
/// stay flat.
///
/// RED because the unguarded dispatch leaks every self-dispatch into the ring
/// (HEAD: ~17-21 records per chip click), so `current_subscriber_len()` jumps.
#[test]
fn devtools_window_own_event_does_not_grow_n_events_captured_count() {
    on_main(|| {
        let (mut app, _main, devtools) = build_two_window_inspector();

        let len_before = openapp_devtools::current_subscriber_len();
        let ring_baseline_before = ring_baseline();

        // Self-click EACH mode chip (Worst/Aggregate/Timeline) at its
        // EXACT painted rect, all through the production app.on_event entry.
        for mode in ALL_MODES {
            let (cx, cy) = rect_center(devtools_flame_chip_rect(&app, devtools, mode));
            let result = app.on_event(devtools, &{
                let __w606_input_0 = cx;
                let __w606_input_1 = cy;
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
            assert_eq!(
                result,
                EventResult::Handled,
                "[setup] the {mode:?} mode-chip MouseDown at ({cx},{cy}) must be \
                 Handled by the DevTools window's FrameFlameGraphPane"
            );
        }

        let len_after = openapp_devtools::current_subscriber_len();

        // PAIRED underlying-record assertion (band-aid guard): the DevTools
        // window's own dispatch Events must be ABSENT from the ring too, so the
        // displayed-count assertion cannot be satisfied by merely subtracting
        // the inspector's clicks from the rendered number.
        let dispatch_for_devtools = dispatch_events_for_window(ring_baseline_before, devtools);
        assert_eq!(
            dispatch_for_devtools,
            0,
            "ARCH §15.5 (paired underlying-record guard): after four DevTools \
             self-clicks the ring still holds {dispatch_for_devtools} \
             `runtime::dispatch_event` Event(s) attributed to the DevTools window \
             (window_id == {}). The displayed-count flatness below must be \
             achieved by SUPPRESSING the self-dispatch at the producer (AP#18 \
             dispatch guard), not by filtering the rendered count.",
            devtools.raw().get(),
        );

        assert_eq!(
            len_after,
            len_before,
            "ARCH §15.5 no-feedback-loop BINDING: clicking the inspector's OWN \
             flame mode chips must NOT grow the 'N events captured' count \
             (current_subscriber_len(), window_widget.rs:764). Before={len_before} \
             After={len_after} (jump={}). HEAD leaks every self-dispatch through \
             the UNGUARDED `Runtime::dispatch_event` (runtime.rs:3242/3272), so \
             the count climbs on the inspector's own interaction. GREEN when the \
             AP#18 producer-side dispatch guard drops the DevTools window's own \
             dispatch records at the source.",
            len_after as i64 - len_before as i64,
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 3 — HitTestReplay excludes the DevTools window's self-dispatches.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** After (a) a DevTools self-click and (b) a real inspected
/// MAIN pointer, [`panes::HitTestReplay`] must EXCLUDE the self-click (by its
/// chip-center `click_point`) and INCLUDE the MAIN dispatch.
///
/// RED because the unguarded DevTools dispatch leaks its `event::dispatch`
/// SpanEnter (with pos_x/pos_y) into the ring, so HitTestReplay surfaces the
/// inspector's OWN click as a pointer dispatch (HEAD: click_point == the chip
/// center). GREEN when the producer-side dispatch guard keeps the DevTools
/// window's `event::dispatch` out of the ring.
#[test]
fn hit_test_replay_excludes_devtools_window_self_dispatches() {
    on_main(|| {
        let (mut app, main, devtools) = build_two_window_inspector();

        // (a) DevTools self-click on the Worst mode chip (its EXACT painted rect).
        let (dx, dy) = rect_center(devtools_flame_chip_rect(&app, devtools, FlameMode::Worst));
        let baseline = ring_baseline();
        let _ = app.on_event(devtools, &{
            let __w606_input_0 = dx;
            let __w606_input_1 = dy;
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

        // ── RING-LEVEL ANCHOR (band-aid-immune) ──
        // `event::dispatch` carries NO window_id, so HitTestReplay can only tell
        // the self-click from the inspected click by COORDINATE — meaning a
        // read-side GEOMETRY filter in the pane could mask the self-click from the
        // RENDER below WITHOUT stopping the leak. We therefore anchor the pane
        // exclusion to the SHARED RING: the DevTools self-click must add ZERO
        // `event::dispatch` SpanEnters and ZERO window-attributed dispatch Events
        // to the ring. Only the AP#18 producer-side dispatch guard satisfies these
        // (a pane geometry-filter cannot — the ring records remain). RED at HEAD.
        assert_eq!(
            event_dispatch_spanenters(baseline),
            0,
            "ARCH §15.5: a DevTools self-click must add ZERO `event::dispatch` \
             SpanEnters to the shared ring (the producer-side dispatch guard drops \
             them). At HEAD the unguarded Runtime::dispatch_event leaks the \
             self-click's dispatch into the ring — which is WHY HitTestReplay \
             surfaces it below. A pane geometry-filter would hide the render but \
             leave these ring records, so it cannot satisfy this anchor."
        );
        assert_eq!(
            dispatch_events_for_window(baseline, devtools),
            0,
            "ARCH §15.5: the DevTools window's own self-click must add ZERO \
             window-attributed `runtime::dispatch_event` (window_id == {devtools:?}) \
             to the ring."
        );

        // (b) A real inspected MAIN pointer (the program's click the inspector
        // is SUPPOSED to replay).
        let main_pt = Point::new(50.0, 50.0);
        let _ = app.on_event(main, &{
            let __w606_input_0 = main_pt.x;
            let __w606_input_1 = main_pt.y;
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

        let dispatches =
            with_current_subscriber(|sub| panes::HitTestReplay::default().dispatches(sub))
                .unwrap_or_default();

        // Identify the self-click by its chip-center click_point (the §15.5
        // "where was the click"). A point matches within 0.5px of (dx,dy).
        let near = |p: Option<Point>, tx: f32, ty: f32| -> bool {
            matches!(p, Some(pt) if (pt.x - tx).abs() < 0.5 && (pt.y - ty).abs() < 0.5)
        };
        let self_click_present = dispatches.iter().any(|d| near(d.click_point, dx, dy));
        let main_click_present = dispatches
            .iter()
            .any(|d| near(d.click_point, main_pt.x, main_pt.y));

        // NON-VACUITY: the MAIN dispatch MUST be in the replay (else the
        // exclusion below could pass because nothing reached the ring at all).
        assert!(
            main_click_present,
            "[non-vacuity] HitTestReplay must INCLUDE the inspected MAIN pointer \
             at ({}, {}) — the program click the inspector is meant to replay; if \
             absent the exclusion assertion below would be vacuous. Replayed \
             click_points: {:?}",
            main_pt.x,
            main_pt.y,
            dispatches.iter().map(|d| d.click_point).collect::<Vec<_>>(),
        );

        // ── The band-aid-immune BINDING assertion (RED without the fix). ──
        assert!(
            !self_click_present,
            "ARCH §15.5 no-feedback-loop BINDING: HitTestReplay must EXCLUDE the \
             DevTools window's OWN self-click at ({dx},{dy}) — the inspector must \
             not replay its own pointer events. At HEAD the unguarded \
             `Runtime::dispatch_event` leaks the DevTools window's `event::dispatch` \
             SpanEnter (carrying pos_x/pos_y) into the shared ring, so the replay \
             pane surfaces the self-click. GREEN when the AP#18 producer-side \
             dispatch guard keeps the DevTools window's dispatch out of the ring. \
             Replayed click_points: {:?}",
            dispatches.iter().map(|d| d.click_point).collect::<Vec<_>>(),
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 4 — CONTROL (GREEN at HEAD): the inspected MAIN window dispatch IS
//            captured. Suppression is window-SPECIFIC, not a blanket drop.
// ════════════════════════════════════════════════════════════════════════

/// **CONTROL — GREEN at HEAD by design (non-vacuity / no-regression guard).**
/// `app.on_event(WindowId::MAIN, MouseDown)` must ADD a `runtime::dispatch_event`
/// Event whose `window_id` field == MAIN: the INSPECTED window is NOT suppressed.
/// This pins window-specificity so the AP#18 fix cannot regress to a blanket
/// drop (which would green the four leak tests while breaking the inspector's
/// whole reason to exist — observing the inspected program's events).
#[test]
fn inspected_window_dispatch_still_reaches_ring_suppression_is_window_specific() {
    on_main(|| {
        let (mut app, main, devtools) = build_two_window_inspector();

        let baseline = ring_baseline();
        let _ = app.on_event(main, &{
            let __w606_input_0 = 50.0;
            let __w606_input_1 = 50.0;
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

        let dispatch_for_main = dispatch_events_for_window(baseline, main);
        let dispatch_for_devtools = dispatch_events_for_window(baseline, devtools);

        assert!(
            dispatch_for_main >= 1,
            "[CONTROL, window-specificity] the INSPECTED MAIN window's dispatch \
             MUST reach the ring: app.on_event(WindowId::MAIN, MouseDown) must add \
             at least one `runtime::dispatch_event` Event with window_id == {} \
             (got {dispatch_for_main}). ARCH §15.5 suppression is window-SPECIFIC \
             (keyed on devtools_opened_window_id()), NOT a blanket drop — the \
             AP#18 dispatch guard must suppress ONLY the DevTools window, never \
             the inspected program. (This control is GREEN at HEAD and stays \
             GREEN after the fix.)",
            main.raw().get(),
        );
        // The MAIN dispatch must NOT be mis-attributed to the DevTools window.
        assert_eq!(
            dispatch_for_devtools,
            0,
            "[CONTROL] a MAIN-window dispatch must carry window_id == MAIN, not the \
             DevTools window id ({}); got {dispatch_for_devtools} DevTools-attributed \
             dispatch Event(s) from a MAIN click.",
            devtools.raw().get(),
        );
    });
}

// ════════════════════════════════════════════════════════════════════════
//  Test 5 — the DevTools window's own signal::set is not captured by the
//            signal panes.
// ════════════════════════════════════════════════════════════════════════

/// **RED at HEAD.** A flame mode-chip click drives the DevTools window's
/// `set_flame_mode` (a scope-local `Signal::set` -> `signal::set` Event). That
/// write is the DevTools window's OWN reactive state, not the inspected
/// program's — so it must NOT enter the shared ring, and the signal panes
/// ([`panes::SignalGraph`] / [`panes::SignalBacktrace`]) must NOT surface it.
///
/// The inspected MAIN body is a `Text` widget that writes NO signal on a click,
/// so any `signal::set` added in a DevTools-self-click batch is the DevTools
/// window's own write (the 2nd leak kind). RED because the unguarded dispatch
/// leaks the `set_flame_mode` `signal::set` (HEAD: 2 writes — flame_mode +
/// selected_frame). GREEN when the producer-side dispatch guard suppresses the
/// whole DevTools dispatch body, including its signal writes.
#[test]
fn devtools_window_own_signal_set_not_captured_by_signal_panes() {
    on_main(|| {
        let (mut app, _main, devtools) = build_two_window_inspector();

        // Snapshot the signal-pane state BEFORE the self-click.
        let writes_before =
            with_current_subscriber(|sub| panes::SignalGraph.writes(sub).len()).unwrap_or(0);

        let baseline = ring_baseline();

        // Drive the DevTools window's set_flame_mode via a mode-chip click
        // (the Worst chip) through the production app.on_event entry.
        let (cx, cy) = rect_center(devtools_flame_chip_rect(&app, devtools, FlameMode::Worst));
        let result = app.on_event(devtools, &{
            let __w606_input_0 = cx;
            let __w606_input_1 = cy;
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
        assert_eq!(
            result,
            EventResult::Handled,
            "[setup] the mode-chip click must be Handled so set_flame_mode runs \
             (and thus EMITS its signal::set — the leak under test)"
        );
        assert_eq!(
            devtools_flame_mode(&app, devtools),
            FlameMode::Worst,
            "[setup] set_flame_mode must have flipped flame_mode to Worst (proof \
             the Signal::set that we assert is absent from the ring actually fired)"
        );

        let (signal_set_count, written_ids) = signal_sets_since(baseline);

        // ── The band-aid-immune BINDING assertion (RED without the fix). ──
        assert_eq!(
            signal_set_count, 0,
            "ARCH §15.5 no-feedback-loop BINDING: the DevTools window's OWN \
             `set_flame_mode` signal write must NOT enter the shared trace ring. \
             After one mode-chip self-click the ring gained {signal_set_count} \
             `signal::set` Event(s) (written signal ids {written_ids:?}) — the \
             inspector's own reactive state leaking via the UNGUARDED \
             `Runtime::dispatch_event` (runtime.rs:3242/3272). The inspected MAIN \
             body (a Text widget) writes no signal on a click, so these are the \
             DevTools window's own writes. GREEN when the AP#18 producer-side \
             dispatch guard suppresses the whole DevTools dispatch body."
        );

        // And the signal panes must not gain the write either (the read-side
        // consequence of the leak — SignalGraph::writes / SignalBacktrace
        // surface the DevTools window's own set_flame_mode).
        let writes_after =
            with_current_subscriber(|sub| panes::SignalGraph.writes(sub).len()).unwrap_or(0);
        assert_eq!(
            writes_after, writes_before,
            "ARCH §15.5: SignalGraph::writes must not gain the DevTools window's \
             own set_flame_mode write. Before={writes_before} After={writes_after}. \
             The DevTools window's reactive writes are not the inspected program's \
             — they must never reach the ring the signal panes read."
        );
        // SignalBacktrace for each leaked id must be empty (it reads the same
        // ring). Resolve via the written ids captured above.
        for id in &written_ids {
            let entries = with_current_subscriber(|sub| {
                panes::SignalBacktrace { signal_id: *id }.entries(sub).len()
            })
            .unwrap_or(0);
            assert_eq!(
                entries, 0,
                "ARCH §15.5: SignalBacktrace for the DevTools window's own \
                 set_flame_mode signal id {id} must be empty (the write must not \
                 have reached the shared ring); got {entries} backtrace entr(ies)."
            );
        }
    });
}
