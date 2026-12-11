//! **P4.7-REDX — EventLog floods / "duplicate-looking" records: the inspector
//! traces its OWN rendering into the shared ring (ARCH §15.5 no-feedback-loop).**
//!
//! AP#15 RED DIAGNOSTIC, MIGRATED to the production TWO-WINDOW shape by
//! P4.7.18-19-fix. The assertion encodes the CORRECT target behavior so the fix
//! flips it GREEN and a trivial band-aid (rename a pane, recolor, delete a
//! feature) cannot satisfy it.
//!
//! # The defect (cold-read confirmed against HEAD)
//!
//! The DevTools window is *a real window with its own widget tree* hosted by
//! the inspected App's event loop (ARCH §15.5, `docs/ARCHITECTURE.md:6155`).
//! Its panes (FrameFlameGraphPane, EventLogPane, …) are ordinary Widgets, so
//! every time the runtime ticks the DevTools window it runs the standard
//! step-6 / step-8 instrumentation: `frame` → `paint::pass` → `widget::paint`
//! span + the companion `widget::paint` Event carrying `widget_id` +
//! `fill_pixel_count` (`crates/openapp-widget/src/runtime.rs:8009-8056`). The
//! trace slot holds the DevTools `ForwardingShim`, whose `on_trace`
//! (`crates/openapp-devtools/src/inner/subscriber.rs:311-322`) and the inner
//! `DevToolsSubscriber::on_trace` (`subscriber.rs:195-214`) push **every**
//! trace into the single shared 10 000-record ring. Absent any
//! originating-window suppression, the inspector's OWN per-frame paint spans
//! are captured into the very ring the inspector reads + renders — at 60fps the
//! DevTools window's own ~dozen-pane paint stream dominates the ring within
//! seconds and reads as a flood of duplicate-looking `widget::paint` records.
//!
//! # Why this witness uses the TWO-WINDOW shape (P4.7.18-19-fix migration)
//!
//! The ORIGINAL witness drove a DEGENERATE single-window shape: it mounted
//! `DevToolsRoot` as the MAIN window's root and treated the main window itself
//! as "the DevTools window". That shape is **unsatisfiable** by the
//! production-correct fix and was a LOCKSTEP-stale gate:
//!
//! - The production fix (ARCH §15.5) suppresses traces by the DevTools window's
//!   **identity** (`devtools_opened_window_id()`), NOT by the root widget type.
//!   The user's principle is that the DevTools *paint events* must never count
//!   as program events — a property of the DevTools *window*, not of any widget
//!   type that a test might mount as a main-window root.
//! - A single window that IS-the-DevTools-window cannot distinguish the
//!   inspector's own paint from the program's paint: there is no inspected
//!   program at all. Suppressing by root-type to satisfy that shape
//!   over-suppressed ~27 production-shape witnesses that mount `DevToolsRoot` as
//!   their MAIN window precisely to OBSERVE their own `widget::paint` spans.
//!
//! So this witness now drives the REAL production topology: a plain INSPECTED
//! app in `WindowId::MAIN` (a `Text` widget that paints `widget::paint`
//! records) AND a SECOND DevTools window (a real `DevToolsRoot` mounted on the
//! `WindowId` that `open_devtools_window` opened, with
//! `devtools_opened_window_id()` set to it). We drive both windows' production
//! `Runtime::tick` (via `WidgetApp::draw(window, …)`), then read the REAL
//! shared ring and assert:
//!
//!   1. the SECONDARY DevTools window's OWN paint records are ABSENT from the
//!      ring (suppressed by the identity-keyed predicate — ARCH §15.5), AND
//!   2. the INSPECTED MAIN app's paint records ARE present (suppression is
//!      window-specific, not a blanket drop, and real painting happened).
//!
//! This keeps the no-self-capture INTENT band-aid-immune while pinning it to
//! the production mechanism the fix actually implements.
//!
//! # What this witness asserts (band-aid-immune, real ring contents)
//!
//! Production-shape drive: build the inspected app via `WidgetApp::new` +
//! `.with_per_window_body` (DevToolsRoot factory), install DevTools + open the
//! secondary DevTools window through the production dispatcher path, register
//! the secondary window's runtime via `window_created`, then drive N real
//! `WidgetApp::draw` frames per window. After the drive we read the REAL shared
//! ring via `with_current_subscriber` and count the `widget::paint` companion
//! **Event** records (the ones that carry `widget_id` + `fill_pixel_count` —
//! proof the widget actually PAINTED, not merely "was walked") resolving each
//! `widget_id` through the relevant window's `runtime.arena()`.
//!
//! The §15.5 BINDING requires the SECONDARY DevTools window's self-paint count
//! to be **ZERO**: "the DevTools must not capture its own rendering into the
//! ring." The witness asserts exactly `devtools_self_paint_records == 0` while
//! `inspected_main_paint_records > 0`.
//!
//! # Why this is RED without the fix
//!
//! Without an originating-window suppression at the producer, every DevTools
//! pane that paints each of the N DevTools-window frames lands a self-attributed
//! `widget::paint` event in the ring → the count is far greater than zero
//! (≈ panes-painted × frames), so assertion (1) FAILS. GREEN once the fix holds
//! a `DevToolsScopeGuard` for the DevTools window's frame (keyed on
//! `devtools_opened_window_id()`), dropping the inspector's own `widget::paint`
//! at the source.
//!
//! # Band-aid immunity
//!
//! - It asserts on REAL ring contents (the count + identity of records after a
//!   real paint drive), NOT a return value, a getter, or a "span fired" proxy.
//! - It resolves `widget_id` → `type_name` through the live per-window arena,
//!   so renaming a constant cannot dodge it, and it recognizes the FULL set of
//!   DevTools surface types, so deleting/renaming one pane cannot make the
//!   flood "disappear".
//! - The companion **Event** (with `fill_pixel_count`), not the unconditional
//!   pre-paint SpanEnter, is what we count — so the fix cannot "pass" by merely
//!   reordering spans; it must actually keep the inspector's painted records
//!   out of the ring.
//! - The control assertion (the INSPECTED MAIN app's records ARE present)
//!   proves the suppression is window-specific and that real painting reached
//!   the ring, so the zero-assertion can never pass vacuously (e.g. because
//!   nothing rendered or the readback broke).

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ring-contents-witness; mechanism=no_devtools_self_paint_in_shared_ring via the production TWO-WINDOW drive (install_devtools + open_devtools_window -> a SECOND DevTools window; an inspected Text app in WindowId::MAIN) — reads the REAL shared trace ring (with_current_subscriber) and asserts ZERO `widget::paint` companion Events whose widget_id resolves (through the SECONDARY DevTools window's runtime.arena) to a DevTools-window widget type_name, while the INSPECTED MAIN app's records ARE present, per ARCH §15.5 no-feedback-loop BINDING (suppression keyed on devtools_opened_window_id, NOT root widget type) — NOT a return-value / getter / span-fired proxy.

#![forbid(unsafe_code)]

use openapp_devtools::{
    devtools_opened_window_id, install_devtools_with, open_devtools_window,
    with_current_subscriber, DevToolsConfig,
};
use openapp_geo::{Size, WidgetId};
use openapp_platform::window::{
    empty_window_handle_for_test_support, install_production_dispatcher_for_test_support,
};
use openapp_platform::{App, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetApp};
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// Every DevTools-window widget `type_name` — the root + all five §15.5 panes
/// + the three extra surfaces. Source of truth: the `fn type_name` returns in
/// `crates/openapp-devtools/src/inner/window_widget.rs` (root) and
/// `crates/openapp-devtools/src/inner/panes_widget/*.rs`. A `widget::paint`
/// event whose `widget_id` resolves (in the SECONDARY DevTools window's own
/// arena) to ANY of these is the inspector tracing its OWN rendering — which
/// the §15.5 no-feedback-loop BINDING forbids from reaching the shared ring.
///
/// Recognizing the WHOLE set (not just one pane) is the band-aid guard:
/// renaming or deleting a single pane cannot make the flood "vanish".
const DEVTOOLS_SELF_TYPE_NAMES: [&str; 9] = [
    "DevToolsRoot",
    "FrameFlameGraphPane",
    "EventLogPane",
    "SignalBacktracePane",
    "DirtyDiffPaneWidget",
    "HitTestPaneWidget",
    "HitTestReplayPaneWidget",
    "SignalGraphPaneWidget",
    "RepaintChainPaneWidget",
];

/// One paint observation: the resolved widget `type_name` plus the real pixel
/// work the runtime attributed to its `paint()` body in this drive.
#[derive(Debug, Clone)]
struct Paint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Build a no-op painter over a real raster surface. The DevTools / inspected
/// widgets paint into it; we read the records they emit, not the pixels.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((600, 400), None);
    let surface = skia_safe::surfaces::raster(&info, None, None)
        .expect("raster surface allocation must not fail");
    openapp_paint::test_support::build_test_painter(surface)
}

/// Read every `widget::paint` companion-Event in the ring AFTER `baseline`
/// whose `widget_id` resolves through `arena` to a `type_name` in `accept`.
/// Counts the DELTA since `baseline` so the process-global `install_devtools`
/// OnceLock ring (which accumulates across every test in the binary) does not
/// contaminate the measurement.
fn paints_matching(
    arena: &openapp_widget::WidgetArena,
    baseline: usize,
    accept: &[&str],
) -> Vec<Paint> {
    with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // The COMPANION Event carries widget_id + fill_pixel_count and is
            // emitted only AFTER the paint body — proof the widget actually
            // PAINTED, not merely "was walked" (the SpanEnter would prove only
            // the latter).
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let raw = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill_pixel_count = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let widget = arena.get(WidgetId::from_raw(raw))?;
                let name = widget.type_name();
                if accept.contains(&name) {
                    Some(Paint {
                        type_name: name.to_string(),
                        fill_pixel_count,
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<Paint>>()
    })
    .unwrap_or_default()
}

/// Drive the production TWO-WINDOW topology and return `(app, main_window,
/// devtools_window)`. MAIN hosts the ACTIVE `InspectedAppBody` (self-dirtying per frame); the SECONDARY
/// window is a real DevTools window (`DevToolsRoot`) opened via the production
/// `open_devtools_window` path with `devtools_opened_window_id()` set to it.
///
/// One warmup paint per window runs here so layout bounds exist; callers
/// snapshot the ring baseline AFTER this returns so warmup self-paints don't
/// skew the measured drive.
/// INSPECTED MAIN body — an ACTIVE app shape: `paint()` reads the
/// `tick` signal (a PaintOnly subscription) and bumps it, so every
/// frame marks the widget paint-dirty for the NEXT frame (the
/// animation/live-app shape). This matters post-steady-idle-skip
/// (ARCH §15.3 `paint::idle_skip`): an IDLE inspected window now
/// legitimately paints nothing and lands NOTHING in the ring — which
/// is the §15.5 flood fix seen from the other side. These witnesses
/// pin the suppression of the DevTools window's OWN records, so their
/// non-vacuity control needs an inspected app that genuinely paints
/// every driven frame.
struct InspectedAppBody {
    tick: Signal<u32>,
}

impl InspectedAppBody {
    fn new() -> Self {
        Self {
            tick: Signal::new(0u32),
        }
    }
}

impl Renderable for InspectedAppBody {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // PaintOnly read → this widget subscribes to `tick`; the bump
        // below re-dirties it for the next frame (always-active shape).
        let t = self.tick.get();
        self.tick.set(t.wrapping_add(1));
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(0x30, 0x30, 0x38)),
        );
    }
}

impl Widget for InspectedAppBody {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        _event: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::event::EventResult {
        openapp_platform::event::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "InspectedAppBody"
    }
}

fn build_two_window_inspector() -> (WidgetApp, WindowId, WindowId) {
    // Production dispatcher so `open_devtools_window` -> `WindowHandle::open`
    // returns `Ok` (allocates a real secondary WindowId) instead of
    // `RuntimeUnavailable`. The returned guard keeps the dispatcher registry
    // alive only while the builder runs; the draws below do NOT call
    // `WindowHandle::open`, so it is safe to drop the guard at builder return.
    openapp_platform::window::take_open_window_request_count_for_test_support();
    let _dispatcher = install_production_dispatcher_for_test_support();

    // INSPECTED MAIN body = the ACTIVE InspectedAppBody (self-dirtying
    // per frame — see its rustdoc); the per-window factory mounts a real
    // DevToolsRoot for the SECOND window.
    let inspected = || WidgetApp::root(InspectedAppBody::new());
    let mut app = WidgetApp::new(inspected).with_per_window_body(
        |_id: WindowId| -> Box<dyn openapp_widget::Widget> {
            openapp_widget::build_arena::paint_build(openapp_devtools::build_devtools_root_widget)
        },
    );

    // Install DevTools + open the SECOND (DevTools) window through the
    // production path. `open_devtools_window` calls `WindowHandle::open`, which
    // (under the production dispatcher) allocates a secondary WindowId and sets
    // `DEVTOOLS_OPENED_WINDOW_ID` -> `devtools_opened_window_id()`.
    //
    // PROCESS-GLOBAL note: `DEVTOOLS_OPENED_WINDOW_ID` + the `install_devtools`
    // OnceLock are process-global first-write-wins. Both test fns route onto the
    // SAME singleton worker thread (`common::on_main`), so the FIRST fn to run
    // sets the opened id permanently; the SECOND fn's `open_devtools_window` is
    // an idempotent no-op (returns Ok without enqueuing a new window). We
    // therefore read `devtools_opened_window_id()` (set by whichever fn ran
    // first) and register THIS fresh `WidgetApp`'s runtime for that id directly
    // below — independent of the deferred-creation queue, which the first fn may
    // already have drained.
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
    // exactly as production does on the next `about_to_wait` tick. We call
    // `window_created` directly for `devtools_window` (idempotent: it allocates
    // the runtime + invokes the per-window-body factory on first registration),
    // so it works whether or not the deferred-creation queue still holds this id
    // for this fresh `WidgetApp` (see the PROCESS-GLOBAL note above).
    let h = empty_window_handle_for_test_support(devtools_window);
    app.window_created(devtools_window, &WindowConfig::default(), &h);
    assert!(
        app.runtime(devtools_window).is_some(),
        "window_created must have registered the secondary DevTools window's runtime",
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
        "the secondary DevTools window's runtime must root a DevToolsRoot (mounted \
         by the per-window-body factory in window_created)",
    );

    // Warmup paint per window so WidgetBounds / last-painted geometry exist.
    let mut painter = make_painter();
    app.draw(WindowId::MAIN, &mut painter, VIEWPORT);
    app.draw(devtools_window, &mut painter, VIEWPORT);
    let _ = openapp_paint::test_support::drain_test_painter(painter);

    (app, WindowId::MAIN, devtools_window)
}

/// Snapshot the shared ring length (records seen so far across the binary).
fn ring_baseline() -> usize {
    with_current_subscriber(|sub| sub.records().count()).unwrap_or(0)
}

/// Drive `n` real frames of `window` through the production `WidgetApp::draw`
/// path (which routes into `Runtime::tick`), measured as a SEPARATELY-baselined
/// batch, and return the `widget::paint` companion-Events those frames produced
/// whose `widget_id` resolves through `window`'s OWN arena to a `type_name` in
/// `accept`.
///
/// # Why per-window baselined batches (cross-arena id-collision guard)
///
/// `WidgetApp::draw(window, …)` ticks ONLY that window's runtime, so the ring
/// records produced between the pre-drive `ring_baseline()` and the post-drive
/// readback come EXCLUSIVELY from `window`. That matters because each per-window
/// [`Runtime`] owns an independent [`WidgetArena`] whose `WidgetId` space starts
/// at 1 — so the inspected MAIN `Text` widget and a secondary `FrameFlameGraphPane`
/// can share the SAME numeric id. Resolving a MAIN-window record's `widget_id`
/// through the SECONDARY arena would therefore mis-attribute it to a DevTools
/// surface (a false self-paint). Baselining each window's drive separately and
/// resolving each batch through its OWN arena removes that ambiguity: every
/// record in the batch genuinely belongs to `window`.
fn drive_and_collect(
    app: &mut WidgetApp,
    window: WindowId,
    n: usize,
    accept: &[&str],
) -> Vec<Paint> {
    let baseline = ring_baseline();
    let mut painter = make_painter();
    for _ in 0..n {
        app.draw(window, &mut painter, VIEWPORT);
    }
    let _ = openapp_paint::test_support::drain_test_painter(painter);

    let runtime: &Runtime = app
        .runtime(window)
        .expect("the driven window has a registered runtime");
    paints_matching(&runtime.arena(), baseline, accept)
}

/// **RED without the fix.** Drive the inspected MAIN app + the SECOND DevTools
/// window several production-shape frames, and assert the shared trace ring
/// captured ZERO of the SECONDARY DevTools window's OWN rendering (the ARCH
/// §15.5 no-feedback-loop BINDING, keyed on `devtools_opened_window_id()`),
/// while the INSPECTED MAIN app's records ARE present.
#[test]
fn inspector_does_not_capture_its_own_rendering_into_the_shared_ring() {
    on_main(|| {
        let (mut app, main, devtools) = build_two_window_inspector();

        // Drive a handful of real frames of EACH window in a separately-baselined
        // batch (see `drive_and_collect` — the cross-arena id-collision guard).
        // Each DevTools-window draw runs that window's step-6/step-8
        // instrumentation under the suppression guard; each MAIN draw runs the
        // inspected app's instrumentation un-suppressed.
        const FRAMES: usize = 6;
        let self_paints = drive_and_collect(&mut app, devtools, FRAMES, &DEVTOOLS_SELF_TYPE_NAMES);
        let inspected = drive_and_collect(&mut app, main, FRAMES, &["InspectedAppBody"]);

        // ── Control / non-vacuity: the INSPECTED MAIN app MUST reach the ring.
        // This proves (a) real painting happened, (b) the readback works, and
        // (c) suppression is window-SPECIFIC (not a blanket drop). If this is
        // empty the zero-assertion below would be vacuous. ──
        assert!(
            !inspected.is_empty() && inspected.iter().any(|p| p.fill_pixel_count >= 1),
            "[non-vacuity] the INSPECTED MAIN app (the active `InspectedAppBody` in \
             WindowId::MAIN) must land `widget::paint` Event(s) with \
             fill_pixel_count >= 1 in the shared ring — proof that real painting \
             reached the ring AND that the DevTools suppression is \
             window-specific, not a blanket drop. Got {} inspected paint \
             record(s): {inspected:?}",
            inspected.len(),
        );

        // ── The band-aid-immune BINDING assertion (RED without the fix). ──
        // The shared ring must contain ZERO records attributable to the
        // SECONDARY DevTools window's OWN rendering. Without the identity-keyed
        // suppression it contains ≈(panes painted × FRAMES) such records.
        let self_count = self_paints.len();
        let distinct: std::collections::BTreeSet<&str> =
            self_paints.iter().map(|p| p.type_name.as_str()).collect();
        assert_eq!(
            self_count,
            0,
            "ARCH §15.5 no-feedback-loop BINDING: the SECOND DevTools window \
             (devtools_opened_window_id() == {devtools:?}) must NOT capture its \
             OWN rendering into the shared trace ring. After driving {FRAMES} \
             production-shape frames, the ring holds {self_count} `widget::paint` \
             Event(s) whose widget_id resolves (in the DevTools window's own \
             arena) to a DevTools surface — the inspector tracing ITSELF. \
             Distinct self-painting surfaces: {distinct:?}. The fix must hold a \
             DevToolsScopeGuard for the DevTools window's frame (keyed on \
             devtools_opened_window_id()) so these self-paint records never \
             reach the ring. Meanwhile {} inspected MAIN record(s) ARE present, \
             confirming the suppression is window-specific.",
            inspected.len(),
        );
    });
}

/// **RED without the fix (companion: the flood GROWS per frame).** Driving MORE
/// DevTools-window frames must NOT capture more self-paint records: the BINDING
/// target is ZERO regardless of frame count. Meanwhile the inspected MAIN app's
/// records DO accumulate with its frames (control).
#[test]
fn inspector_self_tracing_does_not_grow_the_shared_ring_per_frame() {
    on_main(|| {
        let (mut app, main, devtools) = build_two_window_inspector();

        // Larger drive — the steady-state flood. The DevTools window's
        // self-capture count must be ZERO per the §15.5 BINDING; without the
        // fix it is large (≈ panes × frames). Each window's drive is a
        // separately-baselined batch (cross-arena id-collision guard).
        const MANY_FRAMES: usize = 12;
        let many = drive_and_collect(&mut app, devtools, MANY_FRAMES, &DEVTOOLS_SELF_TYPE_NAMES);
        // Drive the inspected MAIN app too, so the control set grows.
        let inspected = drive_and_collect(&mut app, main, MANY_FRAMES, &["InspectedAppBody"]);

        // Control: the inspected app's records DO grow with its frames — the
        // ring + readback are live and a non-suppressed window reaches the ring.
        assert!(
            inspected.len() >= MANY_FRAMES,
            "[control] driving {MANY_FRAMES} frames of the INSPECTED MAIN app \
             must land >= {MANY_FRAMES} `widget::paint` Event(s) in the ring \
             (one per InspectedAppBody paint); got {}. If this is low the ring/readback is \
             broken and the zero-assertion below would be vacuous.",
            inspected.len(),
        );

        assert_eq!(
            many.len(),
            0,
            "ARCH §15.5 no-feedback-loop BINDING: driving {MANY_FRAMES} frames \
             of the open DevTools window (devtools_opened_window_id() == \
             {devtools:?}) must capture ZERO of its own paint records into the \
             shared ring — the ring must not 'fill in seconds' with the \
             inspector's own 60fps rendering. Got {} self-paint Event(s) (≈ \
             DevTools-panes-painted × frames): {:?}. The fix holds the \
             DevToolsScopeGuard for the DevTools window's frame so this is 0 \
             regardless of how many frames run. (Control: {} inspected MAIN \
             record(s) DID accumulate.)",
            many.len(),
            many.iter().map(|p| p.type_name.clone()).collect::<Vec<_>>(),
            inspected.len(),
        );
    });
}
