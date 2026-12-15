//! **P4.9.1 — DevTools data-bearing goldens (dt-empty-1 + dt-data-2).**
//!
//! Closes the F10 "green-but-broken on empty data" trap for the DevTools pane
//! corpus. The 8 pane pseudo-state golden suites (`v23_p4_27b_*` /
//! `v23_p4_27c_*`) paint each pane onto a surface that was NEVER fed a producer
//! frame — every committed PNG renders the `(no data)` / `(no frames captured
//! yet)` empty hint, so a regression in per-state styling of POPULATED rows/bars
//! is invisible. And the data-bearing corpus (`p4_4_6/*/data_bearing_dark.png` +
//! `p4_4_1/flame_graph/...`) covers only 4 panes + flame graph, dark-only.
//!
//! This file adds, through the **P4.4.6 production-shape harness** (NEVER
//! `sub.on_trace(hand_built_trace)`):
//!
//!   - **D1 (dt-empty-1)** — a DATA-BEARING pseudo-state golden corpus per pane:
//!     `p4_27_data/<pane>/<state>_<theme>.png` for each of the 8 panes ×
//!     {idle, hover, pressed, focus, disabled} × {light, dark}, painted over a
//!     POPULATED ring (the companion to the existing empty-hint pseudo-state
//!     cells, which stay).
//!   - **E1/E2 (dt-data-2)** — data-bearing goldens closing the pane + theme
//!     gaps: `p4_9_1_data/<pane>/data_bearing_<theme>.png` for all 8 panes ×
//!     {light, dark} (E1 = light for every pane; E2 = dark for the 3 previously
//!     missing panes `event_log` / `signal_graph` / `hit_test`).
//!
//! ## Producer-driven, not synthesized (the BINDING)
//!
//! The ring is populated by driving REAL producer frames through the P4.4.6
//! production-shape harness (`install_devtools` + `openapp_widget::WidgetApp::draw →
//! Runtime::tick`, sharing the process-global ring) — a `SignalRoot` that writes
//! a signal during its layout/paint bodies (lights up dirty_diff / repaint_chain
//! / signal_graph / signal_backtrace / event_log / flame_graph) and a `HitRoot`
//! driven a real `MouseDown` through Seam A (lights up hit_test / hit_test_replay).
//! No `sub.on_trace(..)`, no hand-built `Trace`. The panes are then painted via a
//! `PaintCtx::new` over the chosen theme + pseudo-state bit (the
//! `v23_p4_27*` suite shape) — now data-bearing because they read the populated
//! process-global ring through `with_current_subscriber`.
//!
//! ## No-false-green data pre-check
//!
//! Every data-bearing cell is gated on a `non_theme_bg_pixels ≥ DATA_PIXEL_FLOOR`
//! pre-check computed BEFORE the golden compare: a regression that drops the pane
//! back to the empty hint (≈700 px) fails the data pre-check (the populated render
//! draws ≫ that — tens of thousands of px), not just the golden. The empty-pane
//! trap cannot recur silently.
//!
//! ## AP#15 / AP#18 (D6) — RED-on-disk-first + revert-replay
//!
//! These goldens are STRICTLY RED-on-disk first: there is no committed PNG for
//! the populated/light/missing-pane cells, so the enforced `assert_golden_with`
//! returns `GoldenError::Missing` (RED) until the maker drives a real producer
//! frame, confirms a data-bearing render (`non_theme_bg_pixels` ≫ the empty
//! hint), and commits the baseline via `UPDATE_GOLDENS=1`. Revert-replay:
//! mutating a committed populated PNG → RED; reverting a pane's per-state row
//! styling → the matching cell RED; a regression to the empty hint → the data
//! pre-check RED. The empty-data harness this complements stays GREEN under
//! either mutation — that is dt-empty-1 / dt-data-2.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::prepared_pane;

use crate::common;
use common::flame_witness::FlameWitnessHarness;
use common::on_main;

use openapp_devtools::{
    install_devtools_with, structural_layout_for_test, with_current_subscriber, DevToolsConfig,
    DirtyDiffPaneWidget, EventLogPane, FrameFlameGraphPane, HitTestPaneWidget,
    HitTestReplayPaneWidget, RepaintChainPaneWidget, SignalBacktracePane, SignalGraphPaneWidget,
    StructuralFlameBar,
};
use openapp_paint::test_support::golden::{assert_golden_with, GoldenMode};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{EventResult, UiEvent};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{pseudo, EventCtx, PaintCtx, Renderable, Widget, WidgetApp, WidgetArena};

// ─── Production-shape producing roots (cited from P4.4.6, D7 — not forked) ───

/// A production-shape inspected root that writes a signal DURING its own paint
/// body — the §15.5 "source of unwanted relayouts" shape. Mirrors
/// `p4_4_6_pane_resurrection_production_shape.rs::SignalRoot` (the pattern D1/E
/// cite). **P4.15.17 / ADR §(g):** the connected solve does NOT invoke
/// `Renderable::layout`, so the layout-body write no longer fires; each tick
/// lands `frame → paint::pass → widget::paint → signal::set` (the layout phase
/// emits the per-root `layout::solve` / per-node `layout::commit` under
/// `layout::pass`), lighting up the signal / dirty-diff / repaint-chain /
/// event-log / flame-graph panes.
struct SignalRoot {
    dirty_src: Signal<u32>,
}
impl SignalRoot {
    fn new() -> Self {
        Self {
            dirty_src: Signal::new(0u32),
        }
    }
    fn bump(&self) {
        let n = self.dirty_src.get().wrapping_add(1);
        self.dirty_src.set(n);
    }
}
impl Renderable for SignalRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bump();
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x20, 0x20, 0x28)));
    }
}
impl Widget for SignalRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SignalRoot"
    }
}

/// An Interactive root that handles `MouseDown` so a real `event::dispatch` SPAN
/// + a `widget::handle` SPAN land in the ring when a pointer is driven through
/// Seam A — lighting up the hit_test / hit_test_replay panes. Mirrors P4.4.6's
/// `HitRoot`.
struct HitRoot;
impl Renderable for HitRoot {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(0x28, 0x20, 0x20)));
    }
}
impl Widget for HitRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _c: &mut EventCtx<'_>,
        e: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = e {
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }

    fn type_name(&self) -> &'static str {
        "HitRoot"
    }
}

fn producer_harness<W: Widget + 'static>(
    root: W,
    window: openapp_platform::WindowId,
) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    // The producer writes the LIVE ring (the goldens replay the scene onto
    // the fixture ring afterwards).
    openapp_devtools::set_fixture_ring_for_test(false);
    let app =
        openapp_widget::WidgetApp::new_as_once(window, || openapp_widget::WidgetApp::root(root));
    {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    }
}

// `populate_ring` observes the actual live producer cell, keeping its
// trace precondition and its owned-reader publication.

/// Deterministic-clock seed for the populate drive (P4.15.17, ruling #16). The
/// event_log pane renders `[<wall_time_ns>]` as a leading column; under the
/// real monotonic clock those values jitter run-to-run AND change DIGIT COUNT
/// (e.g. `[503667]` vs `[1048250]`), shifting the column width and reflowing
/// every row horizontally — which blows the data-bearing PerPixelMae golden
/// past its 0.05 gate non-deterministically (the wave-5 BLOCKER 2 flake). By
/// freezing the trace clock on this thread to a fixed, strictly-monotonic
/// sequence for the entire producer drive, every emitted `wall_time_ns` is
/// BYTE-IDENTICAL run-to-run, so the rendered `[<ns>]` column never changes
/// width and the golden compares MAE → 0. The freeze is THREAD-LOCAL and
/// guard-scoped (un-frozen the instant the drive returns); production is
/// untouched (the override is `None` unless a test installs it). The 6-digit
/// `start` keeps the rendered column the same width family the witness's
/// pinned `format_event_log_line` shape documents, and the non-zero `step`
/// keeps span durations positive (so flame-bar widths stay well-formed).
const FROZEN_CLOCK_START_NS: u64 = 500_000;
const FROZEN_CLOCK_STEP_NS: u64 = 250;

/// Drive the producer frames that populate the process-global ring for ALL 8
/// panes. Idempotent across tests (the ring is a process-global `OnceLock`; it
/// accumulates). Returns the captured producer signal id (for SignalBacktrace).
///
/// The entire drive runs under a frozen, deterministic trace clock (ruling #16
/// — see [`FROZEN_CLOCK_START_NS`]) so the `wall_time_ns` every emitted span /
/// event carries is byte-identical across runs; the guard un-freezes the clock
/// the moment this function returns.
fn populate_ring() -> (HeadlessHarness<WidgetApp>, u64) {
    let _clock =
        openapp_trace::__freeze_clock_for_test(FROZEN_CLOCK_START_NS, FROZEN_CLOCK_STEP_NS);
    // Signal-family panes (dirty_diff / repaint_chain / signal_graph /
    // signal_backtrace / event_log / flame_graph).
    let mut sig_producer = producer_harness(SignalRoot::new(), openapp_platform::WindowId::MAIN);
    let _ = sig_producer.tick();
    sig_producer
        .app()
        .runtime(openapp_platform::WindowId::MAIN)
        .expect("signal producer runtime")
        .mark_root_paint_dirty_window_scoped();
    let _ = sig_producer.tick();
    let sid = {
        let rt = sig_producer
            .app()
            .runtime(sig_producer.window_id())
            .unwrap();
        let arena = rt.arena();
        (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
            .downcast_ref::<SignalRoot>()
            .unwrap()
            .dirty_src
            .id()
            .as_u64()
    };
    assert!(
        with_current_subscriber(|sub| openapp_devtools::panes::SignalGraph
            .writes(sub)
            .iter()
            .any(|write| write.signal_id == sid))
        .unwrap(),
        "real producer write reaches the trace ring"
    );
    // Hit-test-family panes (hit_test / hit_test_replay) — a real MouseDown
    // through Seam A so the production `event::dispatch` SPAN lands.
    let mut hit_producer = producer_harness(
        HitRoot,
        openapp_platform::WindowId::from_raw(std::num::NonZeroU64::new(621).unwrap()),
    );
    let _ = hit_producer.tick(); // warmup layout so the center hit-tests a widget
    let ev = {
        let __w606_size: openapp_geo::Size = DEFAULT_SIZE;
        openapp_platform::input_recipe::MouseDown::new(openapp_geo::space::Point::new(
            __w606_size.width / 2.0,
            __w606_size.height / 2.0,
        ))
        .build()
    };
    hit_producer.tick_with_events(std::slice::from_ref(&ev));
    (sig_producer, sid)
}

// ─── Theme + paint-to-surface (the `v23_p4_27*` pseudo-state suite shape) ─────

fn theme_for(is_dark: bool) -> ComputedStyle {
    let t = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_background(t.background)
            .with_color(t.on_background),
    )
}

fn theme_bg(theme: &ComputedStyle) -> Color {
    // theme_for declares literal colors, so resolution is scope-independent.
    match theme.fill(&Theme::light()) {
        Paint::Solid(c) => c,
        _ => Color::rgb(0, 0, 0),
    }
}

/// Paint a pane through a `PaintCtx::new` over `theme` with the given
/// pseudo-state `bit` set on the widget, across the full `DEFAULT_SIZE`
/// surface (the `v23_p4_27*` suite shape). The pane reads the POPULATED
/// process-global ring via `with_current_subscriber`, so the render is
/// data-bearing.
fn paint_pane<W: Widget + 'static>(
    pane: W,
    bit: openapp_widget::PseudoBits,
    theme: &ComputedStyle,
) -> skia_safe::Surface {
    let (w, h) = (DEFAULT_SIZE.width as i32, DEFAULT_SIZE.height as i32);
    let info = skia_safe::ImageInfo::new_n32_premul((w, h), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("data-bearing surface");
    let mut painter = build_test_painter(surface);
    // Declared component state preserves the registered node/model authority;
    // an empty sidecar view cannot substitute for this data-bearing fixture.
    let (arena, id) = WidgetArena::for_detached_widget_paint(Box::new(pane), bit);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: DEFAULT_SIZE,
    };
    // w5-68 — a detached pane paints its PREPARED geometry (b46801d00), or the
    // SignalBacktrace pane's inline row list paints no rows at all. PreparedPane
    // below binds (once), prepares and paints under one fixture owner.
    {
        let ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            theme.clone(),
            1.0,
            id,
            &arena,
        );
        let mut ctx = openapp_devtools::in_instrument_palette(ctx);
        let w = arena.get(id).expect("pane widget");
        prepared_pane::PreparedPane::default().paint(
            w,
            &mut ctx,
            bounds,
            openapp_geo::space::Rect::<openapp_geo::space::Window>::new(
                0.0,
                0.0,
                DEFAULT_SIZE.width,
                DEFAULT_SIZE.height,
            ),
        );
    }
    drain_test_painter(painter).expect("data-bearing drain")
}

/// Count pixels distinct from the THEME background (the pane fills its bounds
/// with the theme background — opaque solid — under the `theme_for` cascade, so
/// the data ROWS are everything that differs from it). The empty-hint render is
/// one short line (~700 px); a populated render draws many rows (≫ that).
fn non_theme_bg_pixels(surface: &mut skia_safe::Surface, bg: Color) -> u32 {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let ok = surface.read_pixels(&info, &mut buf, (w * 4) as usize, (0, 0));
    assert!(ok, "read_pixels failed");
    let bgp = [bg.r(), bg.g(), bg.b(), bg.a()];
    let mut count = 0u32;
    for px in buf.chunks_exact(4) {
        if px.iter().zip(bgp.iter()).any(|(a, b)| a.abs_diff(*b) > 16) {
            count += 1;
        }
    }
    count
}

/// Read a surface's canonical RGBA8 bytes (for the data-vs-empty divergence
/// pre-check).
fn surface_rgba(surface: &mut skia_safe::Surface) -> Vec<u8> {
    let w = surface.width();
    let h = surface.height();
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let ok = surface.read_pixels(&info, &mut buf, (w * 4) as usize, (0, 0));
    assert!(ok, "read_pixels failed");
    buf
}

fn count_diff_pixels(a: &[u8], b: &[u8]) -> u32 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .filter(|(pa, pb)| pa.iter().zip(pb.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count() as u32
}

/// Minimum differing-pixel count between the POPULATED render and the SAME
/// pane×theme×state EMPTY-hint render for the populated render to count as
/// data-bearing. A raw non-background pixel count CANNOT discriminate (several
/// panes' empty hints are verbose — dirty_diff's empty hint is ~8.5k px, denser
/// than flame_graph's data render). The load-bearing discriminator is the
/// DIVERGENCE from the same-cell empty render (the data ROWS the producer frame
/// adds), exactly the P4.4.6 `assert_diverges_from_empty_golden` discipline.
/// Measured data-vs-empty deltas range ~1.6k (hit_test) to ~85k (event_log);
/// 800 sits below the smallest real delta and far above readback noise.
const DATA_VS_EMPTY_FLOOR: u32 = 800;

/// Also require a minimum absolute non-background-pixel count so a degenerate
/// (blank/crashed) render cannot pass the divergence check by being *different*
/// from a non-blank empty render. Every pane's data render draws ≥3k non-bg px;
/// 1500 guards the blank-render degenerate case.
const NON_BLANK_FLOOR: u32 = 1_500;

/// Enforce a data-bearing golden against its same-cell EMPTY-hint render.
///
/// The LOAD-BEARING, DETERMINISTIC dt-empty-1 / dt-data-2 witness (runs for
/// EVERY pane regardless of timestamp determinism):
///   (1) NON-BLANK sanity — the data render painted real content;
///   (2) DATA-VS-EMPTY divergence — the populated render differs from the
///       same-cell empty-hint render by ≥ `DATA_VS_EMPTY_FLOOR` pixels (the
///       populated ROWS). A regression back to the empty hint — the F10
///       empty-pane trap this card kills — fails HERE, deterministically, NOT
///       just the golden. This is the no-false-green gate.
///
/// Every pixel golden uses the same local-change policy, with no per-pane
/// allowance that could hide local timestamp-digit changes. The data-presence
/// guards above remain independent.
fn enforce_data_golden(name: &str, surface: &mut skia_safe::Surface, bg: Color, empty_rgba: &[u8]) {
    assert_populated(name, surface, bg, empty_rgba);
    let mode = GoldenMode::LocalChange;
    assert_golden_with(name, surface, mode).unwrap_or_else(|e| {
        panic!(
            "[P4.9.1] {name} data-bearing golden mismatch ({mode:?}) — regenerate with \
             `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
             --test p4_9_1_devtools_data_bearing_goldens` after visually confirming a populated \
             render. Error: {e}"
        )
    });
}

/// The data-presence guards alone (non-blank + data-vs-empty divergence) —
/// what the LIVE producer's renders must satisfy (w5-68 Option A: the live
/// ring proves the pane lights up from a real write; its pixels are never a
/// golden).
fn assert_populated(name: &str, surface: &mut skia_safe::Surface, bg: Color, empty_rgba: &[u8]) {
    let non_blank = non_theme_bg_pixels(surface, bg);
    assert!(
        non_blank >= NON_BLANK_FLOOR,
        "[P4.9.1 non-blank] {name}: the pane render painted almost nothing \
         (non_theme_bg_pixels={non_blank} < {NON_BLANK_FLOOR}) — a blank/crashed surface."
    );
    let data_rgba = surface_rgba(surface);
    let diff = count_diff_pixels(&data_rgba, empty_rgba);
    assert!(
        diff >= DATA_VS_EMPTY_FLOOR,
        "[P4.9.1 data pre-check] {name}: the POPULATED render is byte-indistinct from the \
         same-cell EMPTY-hint render (differing_pixels={diff} < DATA_VS_EMPTY_FLOOR=\
         {DATA_VS_EMPTY_FLOOR}). The producer frame did not populate the ring, or the pane's \
         data-row paint was reverted — the F10 empty-pane trap. Refusing to commit/compare an \
         empty-hint baseline."
    );
}

const STATES: [(openapp_widget::PseudoBits, &str); 5] = [
    (0, "idle"),
    (pseudo::HOVER, "hover"),
    (pseudo::PRESSED, "pressed"),
    (pseudo::FOCUS, "focus"),
    (pseudo::DISABLED, "disabled"),
];

/// EventLog rows are runtime-owned VirtualList descendants. Calling only the
/// root Renderable::paint draws its chrome, so both old data and empty images
/// were identical. Mount and paint the complete subtree under inspector scope.
///
/// w6-05b2-i — the Signal Backtrace pane's rows are its list child's mounted
/// nodes too: both panes render through this one mounted capture (`name` is
/// the pane's type name).
fn paint_mounted_pane<W: Widget + 'static>(
    name: &'static str,
    build: impl FnOnce() -> W + 'static,
    bit: openapp_widget::PseudoBits,
    theme: &ComputedStyle,
) -> skia_safe::Surface {
    use openapp_platform::{App as _, WindowConfig, WindowId};
    let _inspector = openapp_trace::DevToolsScopeGuard::new();
    let is_dark = theme_bg(theme) == Theme::dark().background;
    let _theme = openapp_style::platform_bridge::force_system_theme_for_test(if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    });
    // w5-117: the pane mounted through the door, in a window whose theme
    // follows the host.
    let own = WindowId::from_raw(std::num::NonZeroU64::new(712).unwrap());
    let mut app = WidgetApp::new_as_once(own, || {
        let build = move || {
            use openapp_widget::Sizable as _;
            openapp_devtools::with_instrument_palette(build())
                .width(DEFAULT_SIZE.width)
                .height(DEFAULT_SIZE.height)
        };
        if bit == pseudo::DISABLED {
            WidgetApp::root(openapp_widgets_testkit::drive::disabled(build))
        } else {
            WidgetApp::root(build())
        }
    });
    app.window_created(
        own,
        &WindowConfig::default(),
        &openapp_platform::window::empty_window_handle_for_test_support(own),
    );
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    let window = harness.window_id();
    let pane = *harness
        .app()
        .runtime(window)
        .unwrap()
        .find(openapp_platform::query::Query::type_name(name))
        .first()
        .expect("actual pane");
    // These are production transitions; keyboard PRESSED on this
    // non-activatable pane is an impossible premise.
    match bit {
        pseudo::HOVER => openapp_widgets_testkit::drive::hover(&mut harness, pane),
        pseudo::FOCUS => openapp_widgets_testkit::drive::focus(&mut harness, pane),
        pseudo::PRESSED => {
            let point = openapp_geo::Point::new(40.0, 105.0);
            let recipient = harness
                .hit_chain(point)
                .first()
                .expect("pointer recipient")
                .widget;
            openapp_widgets_testkit::drive::hold(&mut harness, recipient);
            assert_ne!(
                harness
                    .app()
                    .runtime(window)
                    .unwrap()
                    .arena()
                    .pseudo_state_bits(recipient)
                    & pseudo::ACTIVE,
                0,
                "the captured row must actually be held"
            );
            assert_eq!(
                harness
                    .app()
                    .runtime(window)
                    .unwrap()
                    .arena()
                    .pseudo_state_bits(pane)
                    & pseudo::PRESSED,
                0,
                "pointer hold must not invent the pane's absent keyboard activation"
            );
        }
        pseudo::DISABLED => assert_ne!(
            harness
                .app()
                .runtime(window)
                .unwrap()
                .arena()
                .pseudo_state_bits(pane)
                & pseudo::DISABLED,
            0
        ),
        0 => {}
        _ => panic!("unclassified component reference state"),
    }
    assert_eq!(
        harness
            .app()
            .runtime(own)
            .expect("pane runtime")
            .app_theme_for_test()
            .is_dark(),
        is_dark,
        "precondition: the window's theme is the host's"
    );
    let runtime = harness.app().runtime(own).expect("pane runtime");
    let root_bounds = harness
        .widget_bounds(
            *runtime
                .find(openapp_platform::query::Query::type_name(name))
                .first()
                .expect("the pane"),
        )
        .expect("pane solved bounds");
    assert_eq!(
        root_bounds.size, DEFAULT_SIZE,
        "the pane layout must fill its actual capture viewport"
    );
    let (width, height) = harness.physical_size();
    let mut rgba = harness.framebuffer_rgba();
    let info = skia_safe::ImageInfo::new(
        (width as i32, height as i32),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("pane surface");
    let pixels = skia_safe::Pixmap::new(&info, &mut rgba, width as usize * 4)
        .expect("pane framebuffer pixmap");
    surface.write_pixels_from_pixmap(&pixels, (0, 0));
    surface
}

/// Build a fresh pane instance of the kind identified by `pane`. A closure-per-
/// pane keeps SignalBacktrace bound to the producer's real signal id.
fn paint_named_pane(
    pane: &str,
    sid: u64,
    bit: openapp_widget::PseudoBits,
    theme: &ComputedStyle,
) -> skia_safe::Surface {
    match pane {
        "flame_graph" => paint_pane(FrameFlameGraphPane::new(), bit, theme),
        "event_log" => paint_mounted_pane("EventLogPane", EventLogPane::new, bit, theme),
        "signal_backtrace" => paint_mounted_pane(
            "SignalBacktracePane",
            move || SignalBacktracePane::for_signal(sid),
            bit,
            theme,
        ),
        "signal_graph" => paint_pane(
            SignalGraphPaneWidget::new(openapp_platform::WindowId::MAIN, true),
            bit,
            theme,
        ),
        "dirty_diff" => paint_pane(DirtyDiffPaneWidget::new(), bit, theme),
        "repaint_chain" => paint_pane(RepaintChainPaneWidget::new(), bit, theme),
        "hit_test" => paint_pane(HitTestPaneWidget::new(), bit, theme),
        "hit_test_replay" => paint_pane(HitTestReplayPaneWidget::new(), bit, theme),
        other => panic!("unknown pane {other:?}"),
    }
}

/// The 8 panes the DevTools tab strip exposes (the 8 pseudo-state suites).
const PANES: [&str; 8] = [
    "flame_graph",
    "event_log",
    "signal_backtrace",
    "signal_graph",
    "dirty_diff",
    "repaint_chain",
    "hit_test",
    "hit_test_replay",
];

// ════════════════════════════════════════════════════════════════════════════
//  D1 + E1/E2 — one consolidated drive.
//
//  The ring is a process-global `OnceLock`; populating it is irreversible
//  within a process. To capture each cell's EMPTY-hint baseline (the
//  data-vs-empty divergence reference) BEFORE the ring is populated, BOTH the
//  D1 pseudo-state corpus and the E1/E2 data-bearing corpus are produced in ONE
//  test: capture all empty renders → populate the ring once → enforce every
//  data-bearing cell against its same-cell empty reference. This avoids any
//  cross-test ring-population race (the empty render cannot be re-obtained after
//  population — the same constraint P4.4.6's `a_capture_empty_state_goldens`
//  documents).
// ════════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: ship-gate
#[test]
fn devtools_panes_render_data_bearing_across_states_and_themes() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
                                                      // ── Phase 1: capture EMPTY-hint renders (ring NOT yet populated) ──
                                                      // keyed by (pane, is_dark, bit) so each data cell diverges from its OWN
                                                      // empty reference. SignalBacktrace's empty render is bound id-agnostic
                                                      // (the empty hint does not depend on the bound id).
        let mut empties: std::collections::HashMap<
            (&str, bool, openapp_widget::PseudoBits),
            Vec<u8>,
        > = std::collections::HashMap::new();
        for pane in PANES {
            for is_dark in [false, true] {
                let theme = theme_for(is_dark);
                for (bit, _state) in STATES {
                    let mut surf = paint_named_pane(pane, 1, bit, &theme);
                    empties.insert((pane, is_dark, bit), surface_rgba(&mut surf));
                }
            }
        }

        // ── Phase 2: populate the ring ONCE via real producer frames ──
        //    w5-68 Option A: the LIVE ring proves every pane lights up from a
        //    real write (non-blank + diverges from its empty hint). Its pixels
        //    carry the runtime's internal span set, allocation counts, source
        //    lines and clock, so they are never the golden.
        let (mut producer, live_sid) = populate_ring();
        openapp_widget::devtools_bridge::request(
            openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                window: producer.window_id(),
                enabled: true,
            },
        );
        let _ = producer.tick();
        for pane in PANES {
            if pane == "flame_graph" {
                continue;
            }
            for is_dark in [false, true] {
                let theme = theme_for(is_dark);
                let _refresh = if pane == "signal_graph" {
                    let guard = openapp_trace::DevToolsScopeGuard::new();
                    openapp_widget::devtools_bridge::request(
                        openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                            window: producer.window_id(),
                            enabled: true,
                        },
                    );
                    let _ = producer.tick();
                    assert!(
                        openapp_widget::devtools_bridge::window_signal_owners(producer.window_id())
                            .iter()
                            .any(|owner| owner.signals.iter().any(|id| id.as_u64() == live_sid)),
                        "actual live producer remains an owned reader"
                    );
                    Some(guard)
                } else {
                    None
                };
                let mut surface = paint_named_pane(pane, live_sid, 0, &theme);
                let empty = empties
                    .get(&(pane, is_dark, 0))
                    .expect("empty idle reference captured in phase 1");
                assert_populated(
                    &format!("live/{pane}"),
                    &mut surface,
                    theme_bg(&theme),
                    empty,
                );
            }
        }

        // ── The goldens render the checked-in scene: the known record list
        //    this drive produced when it was captured (common::ring_fixture). ──
        let scene = common::ring_fixture::capture_or_load("p4_9_1_scene");
        common::ring_fixture::replay(&scene);
        // SignalBacktrace binds the producer's paint-body write — the scene
        // carries ≥2 of them (0→1, 1→2) — never the scene's last write.
        let sid = common::ring_fixture::paint_written_signal(&scene)
            .expect("the p4_9_1 scene carries SignalRoot's paint-body `signal::set`");
        let writes = with_current_subscriber(|sub| {
            openapp_devtools::panes::SignalBacktrace { signal_id: sid }
                .entries(sub)
                .len()
        })
        .unwrap_or(0);
        assert!(
            writes >= 2,
            "the scene's producer signal #{sid} must carry ≥2 writes, got {writes}"
        );

        // ── Phase 3a (D1, dt-empty-1): data-bearing pseudo-state corpus ──
        for pane in PANES {
            // P4.15.17 / ruling #18 — the flame cells are RE-SCOPED to STRUCTURAL
            // assertions (Phase 3c below); they no longer carry a timing-derived
            // pixel-MAE golden (a flame bar's WIDTH = duration·scale_x flaked
            // run-to-run). The deterministic panes keep their pixel goldens.
            if pane == "flame_graph" {
                continue;
            }
            for is_dark in [false, true] {
                let tname = if is_dark { "dark" } else { "light" };
                let theme = theme_for(is_dark);
                let bg = theme_bg(&theme);
                for (bit, state) in STATES {
                    let _recorded = if pane == "signal_graph" {
                        {
                            let _quiet = openapp_trace::DevToolsScopeGuard::new();
                            openapp_widget::devtools_bridge::request(
                                openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                                    window: producer.window_id(),
                                    enabled: true,
                                },
                            );
                            let _ = producer.tick();
                        }
                        Some(common::ring_fixture::replay_with_live_signal(
                            &scene, sid, live_sid,
                        ))
                    } else {
                        common::ring_fixture::replay(&scene);
                        None
                    };
                    let mut surface = paint_named_pane(pane, sid, bit, &theme);
                    let empty = empties
                        .get(&(pane, is_dark, bit))
                        .expect("empty reference captured in phase 1");
                    if openapp_env::env_flag("P49_F10_PROBE", openapp_env::Default::Off)
                        && pane == "event_log"
                        && state == "idle"
                        && is_dark
                    {
                        // F10-REGRESSION PROBE (env-gated, never on in CI): overwrite the data
                        // render with the EMPTY-hint bytes → the divergence pre-check must RED,
                        // proving it catches a regression back to the empty hint.
                        let (sw, sh) = (surface.width(), surface.height());
                        let info = skia_safe::ImageInfo::new(
                            (sw, sh),
                            skia_safe::ColorType::RGBA8888,
                            skia_safe::AlphaType::Premul,
                            None,
                        );
                        let mut e = empty.clone();
                        let pm = skia_safe::Pixmap::new(&info, &mut e, (sw * 4) as usize).unwrap();
                        surface.write_pixels_from_pixmap(&pm, (0, 0));
                    }
                    let name = format!("p4_27_data/{pane}/{state}_{tname}");
                    enforce_data_golden(&name, &mut surface, bg, empty);
                }
            }
        }

        // ── Phase 3b (E1/E2, dt-data-2): data-bearing goldens, every pane ──
        //    × both themes (E1 light-for-all; E2 dark-for-the-3-missing — and
        //    dark-for-the-rest too, a strict superset, all enforced).
        for pane in PANES {
            // P4.15.17 / ruling #18 — flame cells re-scoped (Phase 3c).
            if pane == "flame_graph" {
                continue;
            }
            for is_dark in [false, true] {
                let tname = if is_dark { "dark" } else { "light" };
                let theme = theme_for(is_dark);
                let bg = theme_bg(&theme);
                let _recorded = if pane == "signal_graph" {
                    {
                        let _quiet = openapp_trace::DevToolsScopeGuard::new();
                        openapp_widget::devtools_bridge::request(
                            openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
                                window: producer.window_id(),
                                enabled: true,
                            },
                        );
                        let _ = producer.tick();
                    }
                    Some(common::ring_fixture::replay_with_live_signal(
                        &scene, sid, live_sid,
                    ))
                } else {
                    common::ring_fixture::replay(&scene);
                    None
                };
                let mut surface = paint_named_pane(pane, sid, 0, &theme);
                let empty = empties
                    .get(&(pane, is_dark, 0))
                    .expect("empty idle reference captured in phase 1");
                let name = format!("p4_9_1_data/{pane}/data_bearing_{tname}");
                enforce_data_golden(&name, &mut surface, bg, empty);
            }
        }

        // ── Phase 3c (P4.15.17 / ruling #18): the flame cells, STRUCTURAL ──
        //    The flame_graph cells that previously carried a timing-derived
        //    pixel-MAE golden (`p4_27_data/flame_graph/*`,
        //    `p4_9_1_data/flame_graph/*`) are re-scoped to deterministic
        //    STRUCTURAL assertions — the CORRECT test for a flame graph, and the
        //    flake dies by construction (no pixel comparison of a duration·
        //    scale_x width).
        assert_flame_structural_invariants();
    });
}

// ════════════════════════════════════════════════════════════════════════════
//  P4.15.17 / ruling #18 — the flame cells, STRUCTURAL (replaces the timing-
//  derived pixel-MAE golden that flaked ~1/145).
//
//  A flame bar's painted WIDTH = `duration_ns · scale_x` and span durations are
//  inherently run-to-run-variable timing, so a pixel-MAE golden of a flame
//  render is the WRONG test by construction (real durations vary → flake;
//  injected fake durations → defeat the purpose of a flame graph). Ruling #18
//  RE-SCOPES the flame cells to STRUCTURAL assertions over the EXACT production
//  classic-flame layout + color + [other]-collapse path
//  (`structural_layout_for_test`), driven by a synthetic §(g) frame whose
//  durations the witness CHOOSES — so every assertion is deterministic
//  (byte-identical run-to-run) and the flake dies BY CONSTRUCTION.
//
//  Asserts (ruling #18 #2):
//    - the §(g) phases are PRESENT + correctly COLORED + NESTED (incl.
//      `layout::commit` EMITTED + amber-attributed + BUNDLED into [other] when
//      sub-threshold — the NEW PERMANENT GUARDRAIL);
//    - depth/ordering correct (parent precedes child; `frame` is the depth-0
//      full-width root);
//    - point-events (`signal::set`) visible as `MIN_TICK_PX` ticks;
//    - bar widths MONOTONIC in duration (the proportionality PROPERTY);
//    - the [other] bar's width == the TRUE SUM of its members.
// ════════════════════════════════════════════════════════════════════════════

/// Normalized chroma DIRECTION (achromatic floor removed, unit-L1), the same
/// measure `p4_7_13_flame_graph_phase_hues` uses. `None` for an effectively-grey
/// color (no usable hue) — so the neutral [other] bar reads as "no hue".
fn hue_direction(c: Color) -> Option<[f32; 3]> {
    let (r, g, b) = (c.r() as f32, c.g() as f32, c.b() as f32);
    let min = r.min(g).min(b);
    let (cr, cg, cb) = (r - min, g - min, b - min);
    let sum = cr + cg + cb;
    if sum < 18.0 {
        return None;
    }
    Some([cr / sum, cg / sum, cb / sum])
}

fn same_hue(a: [f32; 3], b: [f32; 3]) -> bool {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs() <= 0.18
}

/// The hue family of a color: `None` = neutral/grey (the [other] / default arm),
/// else a clustered chroma direction. Two bars share a family iff `same_hue`.
fn assert_flame_structural_invariants() {
    // The pane viz box (logical px) the classic flame lays into — the same
    // `DEFAULT_SIZE`-derived box `paint_flame_graph` computes (width − 2·PADDING).
    const VIZ_W: f32 = 776.0;
    const VIZ_H: f32 = 552.0;

    // A synthetic §(g) frame exercising EVERY phase ruling #18 names. Durations
    // are CHOSEN (deterministic) so `layout::commit` is reliably SUB-THRESHOLD
    // (two ~150ns slivers → ~1.1px each, below the 4px collapse floor → folded
    // into one [other ×2] remainder) while `layout::solve` / `paint::pass` /
    // `widget::paint` are wide, and `signal::set` is a zero-duration point tick.
    //   frame
    //   ├─ layout::pass
    //   │  ├─ layout::solve        (wide amber)
    //   │  ├─ layout::commit       (sliver → [other])
    //   │  └─ layout::commit       (sliver → [other])
    //   └─ paint::pass             (wide green)
    //      └─ widget::paint        (green)
    //         └─ signal::set       (purple point tick, depth 3)
    let nodes: &[(&str, Option<usize>, u64)] = &[
        ("frame", None, 100_000),           // 0
        ("layout::pass", Some(0), 9_000),   // 1
        ("layout::solve", Some(1), 6_000),  // 2
        ("layout::commit", Some(1), 150),   // 3  sub-threshold
        ("layout::commit", Some(1), 150),   // 4  sub-threshold
        ("paint::pass", Some(0), 90_000),   // 5
        ("widget::paint", Some(5), 55_000), // 6
        ("signal::set", Some(6), 0),        // 7  point tick (depth 3)
    ];

    // Run against BOTH themes (light + dark) — the §(g) hue map is theme-
    // discriminated, and BOTH the cascaded backdrops and the chrome fallback.
    for (label, bg) in [
        ("dark-fallback", Color::rgb(0x33, 0x33, 0x36)),
        ("dark-theme", Color::rgb(0x1E, 0x1E, 0x1E)),
        ("light-theme", Color::rgb(0xF5, 0xF5, 0xF7)),
    ] {
        let bars = structural_layout_for_test(nodes, VIZ_W, VIZ_H, bg);
        let find =
            |name: &str| -> Option<&StructuralFlameBar> { bars.iter().find(|b| b.name == name) };

        // ── (1) §(g) phases PRESENT + depth/ordering correct ──
        let frame = find("frame")
            .unwrap_or_else(|| panic!("[ruling#18 {label}] depth-0 `frame` root present"));
        assert_eq!(
            frame.depth, 0,
            "[ruling#18 {label}] frame is the depth-0 root"
        );
        assert!(
            (frame.width - VIZ_W).abs() < 1.0,
            "[ruling#18 {label}] the `frame` root spans the FULL viz width \
             (classic flame base); got {:.1} of {VIZ_W}",
            frame.width
        );
        let solve = find("layout::solve")
            .unwrap_or_else(|| panic!("[ruling#18 {label}] §(g) `layout::solve` present"));
        assert_eq!(
            solve.depth, 2,
            "[ruling#18 {label}] layout::solve nests at depth 2 under layout::pass"
        );
        let lpass = find("layout::pass")
            .unwrap_or_else(|| panic!("[ruling#18 {label}] `layout::pass` present"));
        assert_eq!(
            lpass.depth, 1,
            "[ruling#18 {label}] layout::pass at depth 1"
        );
        let ppass = find("paint::pass")
            .unwrap_or_else(|| panic!("[ruling#18 {label}] `paint::pass` present"));
        assert_eq!(ppass.depth, 1, "[ruling#18 {label}] paint::pass at depth 1");
        let wpaint = find("widget::paint")
            .unwrap_or_else(|| panic!("[ruling#18 {label}] `widget::paint` present"));
        assert_eq!(
            wpaint.depth, 2,
            "[ruling#18 {label}] widget::paint at depth 2"
        );
        // Parent precedes child everywhere (the containment-clamp order).
        for (i, b) in bars.iter().enumerate() {
            if b.depth == 0 {
                continue;
            }
            assert!(
                bars[..i].iter().any(|p| p.depth == b.depth - 1),
                "[ruling#18 {label}] every depth-{} bar ({:?}) is preceded by a \
                 depth-{} parent",
                b.depth,
                b.name,
                b.depth - 1
            );
        }

        // ── (2) correctly COLORED — layout amber, paint green, signal purple ──
        // layout::pass / layout::solve share ONE hue family (amber); paint::pass
        // / widget::paint share another (green); signal::set a third (purple);
        // frame a fourth (blue). All are distinct CHROMA directions (not the
        // grey default / [other] arm). This pins the §(g) layout-phase →
        // amber attribution (would FAIL if a §(g) layout span fell to the grey
        // `_` default arm — the pre-recolor defect).
        let amber = hue_direction(solve.color).unwrap_or_else(|| {
            panic!("[ruling#18 {label}] layout::solve is a colored (amber) bar, not grey")
        });
        assert!(
            same_hue(amber, hue_direction(lpass.color).unwrap()),
            "[ruling#18 {label}] layout::pass + layout::solve share the amber layout hue"
        );
        let green = hue_direction(ppass.color)
            .unwrap_or_else(|| panic!("[ruling#18 {label}] paint::pass is a colored (green) bar"));
        assert!(
            same_hue(green, hue_direction(wpaint.color).unwrap()),
            "[ruling#18 {label}] paint::pass + widget::paint share the green paint hue"
        );
        let purple = hue_direction(find("signal::set").unwrap().color)
            .unwrap_or_else(|| panic!("[ruling#18 {label}] signal::set is a colored (purple) bar"));
        let blue = hue_direction(frame.color)
            .unwrap_or_else(|| panic!("[ruling#18 {label}] frame is a colored (blue) bar"));
        // ≥3 distinct chroma directions among the phase bars (the §15.5
        // phase-color-coded-flame contract, asserted structurally here too).
        let dirs = [amber, green, purple, blue];
        let mut clusters: Vec<[f32; 3]> = Vec::new();
        for d in dirs {
            if !clusters.iter().any(|c| same_hue(*c, d)) {
                clusters.push(d);
            }
        }
        assert!(
            clusters.len() >= 3,
            "[ruling#18 {label}] the §(g) phases read as ≥3 distinct chroma \
             directions; saw {}",
            clusters.len()
        );

        // ── (3) `layout::commit` EMITTED + amber-attributed + BUNDLED into
        //        [other] when sub-threshold (the NEW PERMANENT GUARDRAIL) ──
        // Neither sub-threshold layout::commit survives as its own bar; BOTH are
        // bundled into exactly one [other ×2] remainder.
        assert!(
            find("layout::commit").is_none(),
            "[ruling#18 {label}] both sub-threshold layout::commit slivers fold \
             into [other] (none survives as its own bar)"
        );
        let others: Vec<&StructuralFlameBar> =
            bars.iter().filter(|b| b.other_members.is_some()).collect();
        assert_eq!(
            others.len(),
            1,
            "[ruling#18 {label}] exactly ONE [other] remainder bar formed"
        );
        let other = others[0];
        assert_eq!(
            other.name, "[other ×2]",
            "[ruling#18 {label}] count-labeled remainder name"
        );
        let members = other.other_members.as_ref().unwrap();
        assert_eq!(
            members.iter().filter(|n| *n == "layout::commit").count(),
            2,
            "[ruling#18 {label}] the discoverable breakdown bundles BOTH \
             layout::commit spans (the §(g) commit phase, amber-mapped, lands in \
             [other] sub-threshold)"
        );
        // The [other] bar is amber-attributable: every bundled member is a
        // layout-phase span → its honest color, were it painted alone, is amber
        // (the guardrail that layout::commit is amber-mapped even when collapsed).
        for m in members {
            assert!(
                m == "layout::commit",
                "[ruling#18 {label}] only layout::commit slivers collapsed here; got {m:?}"
            );
        }
        // The remainder bar's own fill is the neutral [other] hue (a MIX of
        // phases carries no single phase hue) — reads as "no hue" so it never
        // inflates the distinct-phase-hue count.
        assert!(
            hue_direction(other.color).is_none(),
            "[ruling#18 {label}] the [other] bar is neutral (no chroma direction); \
             got {:?}",
            other.color
        );

        // ── (4) [other] width == the TRUE SUM of its members ──
        // Members: two 150ns layout::commit slivers under layout::pass (9000ns,
        // painted ~70px). honest per-sliver width = 150/9000 · lpass_w.
        let lpass_w = lpass.width;
        let per = 150.0 / 9_000.0 * lpass_w;
        let true_sum = (2.0 * per).max(3.0 /* MIN_TICK_PX */);
        assert!(
            (other.width - true_sum).abs() < 0.5,
            "[ruling#18 {label}] the [other] bar's width ({:.3}) == the TRUE SUM \
             of its members' honest widths (≈{true_sum:.3} = 2 × {per:.3}); \
             honest, never faked",
            other.width
        );
        assert_eq!(
            other.duration_ns, 300,
            "[ruling#18 {label}] [other] duration == TRUE SUM of members (150+150)"
        );

        // ── (5) point-events (`signal::set`) visible as MIN_TICK_PX ticks ──
        let sig = find("signal::set").unwrap();
        assert_eq!(sig.depth, 3, "[ruling#18 {label}] signal::set at depth 3");
        assert_eq!(
            sig.duration_ns, 0,
            "[ruling#18 {label}] signal::set is a zero-duration point event"
        );
        assert!(
            (sig.width - 3.0).abs() < 0.01,
            "[ruling#18 {label}] the signal::set point event renders as a \
             MIN_TICK_PX (3px) tick (NOT collapsed into [other], NOT invisible); \
             got {:.2}px",
            sig.width
        );

        // ── (6) bar widths MONOTONIC in duration (the proportionality
        //        PROPERTY, run-to-run stable) ──
        // Among depth-1 children of `frame`: paint::pass (90000ns) is WIDER than
        // layout::pass (9000ns) — width tracks duration order. Among depth-2
        // children of paint::pass vs layout::pass etc. the wider-duration bar is
        // the wider bar. This is the proportionality PROPERTY, not an absolute
        // width (so it never depends on a wall clock).
        assert!(
            ppass.width > lpass.width,
            "[ruling#18 {label}] width monotonic in duration: paint::pass \
             (90000ns, {:.1}px) > layout::pass (9000ns, {:.1}px)",
            ppass.width,
            lpass.width
        );
        assert!(
            solve.width > other.width,
            "[ruling#18 {label}] width monotonic: layout::solve (6000ns, {:.1}px) \
             > the [other] remainder (300ns, {:.1}px)",
            solve.width,
            other.width
        );
    }
}

/// A header is not evidence that the checked-in signal writes were drawn.
#[test]
fn signal_backtrace_component_draws_both_checked_in_write_rows() {
    on_main(|| {
        openapp_text::test_font::install_test_font();
        let _ = install_devtools_with(DevToolsConfig::default());
        let scene = common::ring_fixture::load("p4_9_1_scene");
        common::ring_fixture::replay(&scene);
        let sid =
            common::ring_fixture::paint_written_signal(&scene).expect("two actual fixture writes");
        // w6-05b2-i — the rows are the pane's list child's mounted nodes: the
        // runtime's walk paints them.
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        let mut harness =
            crate::mounted_pane::mount(move || SignalBacktracePane::for_signal(sid), DEFAULT_SIZE);
        crate::mounted_pane::paint(&mut harness, &mut painter);
        let text: Vec<_> = painter
            .paragraph_records
            .iter()
            .filter_map(|r| r.cache_key.as_ref())
            .map(|k| k.paragraph_inputs_for_test().0)
            .collect();
        assert!(
            text.iter().any(|s| s.contains("0 → 1")),
            "missing first actual write row: {text:?}"
        );
        assert!(
            text.iter().any(|s| s.contains("1 → 2")),
            "missing second actual write row: {text:?}"
        );
    });
}
