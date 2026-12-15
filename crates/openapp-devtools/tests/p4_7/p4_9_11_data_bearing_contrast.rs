//! **P4.9.11 / dt-databearing-7 — production-producer data-bearing goldens for
//! event_log + signal_graph in BOTH themes (E1) + per-row legible contrast in
//! BOTH themes (E2).**
//!
//! # Why this file exists
//!
//! The shipped data-bearing corpus (`goldens/p4_4_6/{dirty_diff,
//! signal_backtrace,repaint_chain,hit_test_replay}/data_bearing_dark.png` +
//! `goldens/p4_4_1/flame_graph/data_bearing_depth_stack.png`) is **dark-only**,
//! covers 5/7 panes (NO event_log, NO signal_graph through the production
//! producer), and asserts NO per-row fg/bg contrast — a populated pane could
//! render dark-on-dark and pass (the data-bearing analogue of `v22ld-1` /
//! `dt-contrast-1`).
//!
//! This card adds:
//!
//! - **E1** — data-bearing goldens for **event_log + signal_graph** (the 2
//!   missing production-producer panes) ×{light, dark}, through the P4.4.6
//!   production-shape producer (`install_devtools` + a real producer frame).
//! - **E2** — a per-row fg/bg contrast witness (cites P4.9.8's
//!   `region_contrast_ratio` application pattern, D3) on the populated rows of
//!   event_log + signal_graph in **both** themes — so a populated pane that
//!   renders dark-on-dark FAILS the contrast gate.
//!
//! # The themed runtime drive (both themes — the key vs p4_4_6)
//!
//! P4.4.6's `pane_harness` paints under the transparent `root_default` theme
//! (`resolve_chrome_paint`'s FALLBACK path: always `#333336` + white), so it
//! cannot produce a true light-vs-dark per-row corpus. This file drives the
//! pane through the runtime under a FORCED system theme
//! (`force_system_theme_for_test(Theme::light()/dark())`) — the cascade then
//! resolves the theme background to an opaque solid, so `resolve_chrome_paint`
//! takes the THEMED path (`theme.color` text on `theme.background`) and the
//! pane renders genuinely light-on-light / dark-on-dark per theme. The producer
//! populates the SAME process-global ring (`install_devtools` first-write-wins)
//! the pane reads via `with_current_subscriber`.
//!
//! # Enforced golden + data pre-check (never `let _ =`)
//!
//! Each golden is enforced (panics on `Err`, inheriting the P4.9.1 discard-free
//! shape) and gated on a `non_background_pixels ≥ N` data pre-check so an empty
//! capture cannot masquerade as data-bearing.

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, EventLogPane, SignalGraphPaneWidget,
};
use openapp_geo::{Point, Rect, Size};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::golden::GoldenMode;
use openapp_paint::test_support::text_visibility::assert_pixels_present_in_region;
use openapp_paint::{Color, Paint};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::{force_system_theme_for_test, ForceSystemThemeGuard};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// WCAG 2.1 AA contrast floor for normal text (cite P4.9.8).
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

// ─── Production-shape producer (mirrors P4.4.6's SignalRoot, D7) ──────────
//
// Writes a signal DURING its layout + paint bodies, so each tick lands
// `signal::set` events (which SignalGraph::writes reads) plus the `frame` /
// `widget::*` records (which EventLog::entries reads). peek+set (never get) so
// the write marks no subscriber dirty — no unbounded repaint cascade.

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
        let next = self.dirty_src.get().wrapping_add(1);
        self.dirty_src.set(next);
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

/// Deterministic-clock seed for the producer drive (P4.15.17, ruling #16; applied
/// to THIS file by ruling #25). The `event_log` pane renders `[<wall_time_ns>]`
/// as a leading column; under the real monotonic clock those values jitter
/// run-to-run AND change DIGIT COUNT (e.g. `[503667]` vs `[1048250]`), shifting
/// the column width and reflowing every row horizontally — which blows the
/// data-bearing `event_log` PerPixelMae golden past its 0.05 gate
/// non-deterministically. Mirrors the STABLE sibling
/// `p4_9_1_devtools_data_bearing_goldens.rs::populate_ring` (which has frozen the
/// clock since ruling #16 and is 3/3 stable). The 6-digit `start` keeps the
/// rendered column the same width family; the non-zero `step` keeps span
/// durations positive.
const FROZEN_CLOCK_START_NS: u64 = 500_000;
const FROZEN_CLOCK_STEP_NS: u64 = 250;

/// Drive a real producer frame so the shared ring carries `signal::set`
/// events + frame/widget records (EventLog + SignalGraph data).
///
/// Runs under a frozen, deterministic trace clock (ruling #25 — mirrors
/// `p4_9_1`'s `populate_ring`) so the `wall_time_ns` every emitted span/event
/// carries is byte-identical across runs; the RAII guard un-freezes the clock the
/// instant this function returns. WITHOUT this, the `event_log` pane's leading
/// `[<ns>]` timestamp column changes digit-count run-to-run and the data-bearing
/// golden's per-pixel MAE flakes (ruling #25 — the determinism defect the verifier
/// caught; `crates/openapp-trace/src/clock.rs` documents this exact failure mode).
fn drive_producer_frame() -> HeadlessHarness<WidgetApp> {
    let _clock =
        openapp_trace::__freeze_clock_for_test(FROZEN_CLOCK_START_NS, FROZEN_CLOCK_STEP_NS);
    let _ = install_devtools_with(DevToolsConfig::default());
    // w5-68 — back to the LIVE ring (a previous golden render replayed the
    // fixture scene onto the fixture ring).
    openapp_devtools::set_fixture_ring_for_test(false);
    // Each appearance samples its own deterministic producer history. Prior
    // inspector mounts and teardown must not seed the next appearance.
    openapp_devtools::current_subscriber_handle()
        .unwrap()
        .lock()
        .unwrap()
        .clear();
    let app = WidgetApp::new_once(|| WidgetApp::root(SignalRoot::new()));
    let mut producer = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    producer.tick();
    producer.tick();
    producer.tick();
    producer
}

/// Mount `pane` as the MAIN-runtime root under a FORCED host theme and drive
/// the production runtime paint path; return the harness for sampling. The
/// pane reads the SAME process-global ring the producer just populated.
fn pane_runtime_harness<W: Widget + 'static>(
    pane: W,
    theme: Theme,
    producer: &mut HeadlessHarness<WidgetApp>,
) -> (HeadlessHarness<WidgetApp>, ForceSystemThemeGuard) {
    // This MAIN-mounted inspector fixture must apply the same trace isolation
    // as the real secondary DevTools runtime. Otherwise its live arrival model
    // captures its own unfrozen layout/theme writes and never settles reliably.
    let _observer = openapp_trace::DevToolsScopeGuard::new();
    openapp_widget::devtools_bridge::request(
        openapp_widget::devtools_bridge::InspectRequest::SignalOwners {
            window: producer.window_id(),
            enabled: true,
        },
    );
    let _ = producer.tick();
    let host_dark = theme.is_dark();
    let guard = force_system_theme_for_test(theme);
    // w5-117: the pane mounted through the door, in a window whose theme
    // follows the host.
    let tool = WindowId::from_raw(std::num::NonZeroU64::new(713).unwrap());
    let mut app = WidgetApp::new_as_once(tool, || {
        WidgetApp::root(openapp_devtools::with_instrument_palette(pane))
    });
    let handle = empty_window_handle_for_test_support(tool);
    let cfg = WindowConfig::default().title("p4-9-11-data-bearing");
    app.window_created(tool, &cfg, &handle);
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // tick_n(2): frame 1 settles the theme-signal flush + layout; frame 2
    // paints with the cascade resolved (the P4.9.9 exemplar shape).
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    assert_eq!(
        harness
            .app()
            .runtime(tool)
            .unwrap()
            .app_theme_for_test()
            .is_dark(),
        host_dark,
        "precondition: the window's theme is the host's"
    );
    // D-05: what the Event Log shows is the count's projection.
    let expected = openapp_devtools::current_subscriber_inspected_event_count();
    for _ in 0..32 {
        let rt = harness.app().runtime(tool).unwrap();
        let arena = rt.arena();
        let root = arena.get(palette_child(rt)).unwrap();
        let complete = (root as &dyn std::any::Any)
            .downcast_ref::<EventLogPane>()
            .is_none_or(|pane| pane.visible_rows().len() == expected);
        drop(arena);
        if complete {
            break;
        }
        harness.tick();
    }
    {
        let rt = harness.app().runtime(tool).unwrap();
        let arena = rt.arena();
        if let Some(pane) = (arena.get(palette_child(rt)).unwrap() as &dyn std::any::Any)
            .downcast_ref::<EventLogPane>()
        {
            let rows = pane.visible_rows();
            assert_eq!(
                rows.len(),
                expected,
                "golden must capture the fully drained producer history"
            );
            assert!(
                // D-04: a write reads "signal <site> = <value>".
                rows.iter().any(|row| row.contains(" ms  signal ")),
                "real producer signal writes must be visible"
            );
        }
    }
    {
        let rt = harness.app().runtime(tool).unwrap();
        let arena = rt.arena();
        if let Some(graph) = (arena.get(palette_child(rt)).unwrap() as &dyn std::any::Any)
            .downcast_ref::<SignalGraphPaneWidget>()
        {
            let source = producer.app().runtime(producer.window_id()).unwrap();
            let sources = source.arena();
            let id = (sources.get(source.root().unwrap()).unwrap() as &dyn std::any::Any)
                .downcast_ref::<SignalRoot>()
                .unwrap()
                .dirty_src
                .id()
                .as_u64();
            assert!(
                graph.nodes().iter().any(|node| node.signal_id == id),
                "actual producer reader is in the graph, not just header pixels"
            );
            assert!(
                graph.painted_nodes().iter().any(|node| node.signal_id == id
                    && node.label.starts_with("SignalRoot#")
                    && node.label.contains('→')),
                "actual owning widget and values are submitted"
            );
        }
    }
    (harness, guard)
}

/// Count pixels distinct from BOTH theme backgrounds — a sanity floor that the
/// pane painted real content (header + data rows), not a blank surface.
fn non_background_pixels(rgba: &[u8], w: u32, h: u32) -> u32 {
    // Light + dark theme backgrounds (opaque). A data row's text differs from
    // either; the bg fill matches one of them. Count pixels far from BOTH.
    let dark_bg = [30u8, 30, 30];
    let light_bg = [245u8, 245, 247];
    let row = (w as usize) * 4;
    let mut count = 0u32;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let o = y * row + x * 4;
            let px = [rgba[o], rgba[o + 1], rgba[o + 2]];
            let far_dark = px
                .iter()
                .zip(dark_bg.iter())
                .any(|(a, b)| a.abs_diff(*b) > 24);
            let far_light = px
                .iter()
                .zip(light_bg.iter())
                .any(|(a, b)| a.abs_diff(*b) > 24);
            if far_dark && far_light {
                count += 1;
            }
        }
    }
    count
}

const DATA_PIXEL_FLOOR: u32 = 500;

/// Encode a framebuffer as RGBA8 PNG bytes (for the contrast / text-visibility
/// helpers, which operate on PNG bytes). Mirrors the
/// `contrast_probe::framebuffer_to_png_bytes` shape.
fn framebuffer_to_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png write");
    }
    buf
}

/// A populated-row region of the pane body (logical px → physical px @ scale).
/// The pane fills its body below the chrome; rows render from the top of the
/// body. We sample a band a few rows down (skipping the header line) where a
/// data row's text-on-background pair lives.
fn populated_row_region(scale: u32) -> Rect {
    // Logical: x in [8, 8+560], y in [40, 40+60] — below the header line,
    // spanning several data rows. The pane body fills DEFAULT_SIZE.
    let s = scale as f32;
    Rect {
        origin: Point::new(8.0 * s, 40.0 * s),
        size: Size {
            width: 560.0 * s,
            height: 80.0 * s,
        },
    }
}

/// E1 — render `pane` under `theme`, enforce its data-bearing golden, gated on
/// the data pre-check. Returns the framebuffer + dims for the E2 contrast pass.
fn data_bearing_golden_and_capture<W: Widget + 'static>(
    pane: impl Fn() -> W,
    pane_name: &str,
    theme: Theme,
    theme_name: &str,
) -> (Vec<u8>, u32, u32) {
    // w5-68 Option A — the LIVE ring proves the pane lights up from a real
    // producer frame; its pixels (the runtime's own span set, ids, lines,
    // clock) are never the golden.
    let mut producer = drive_producer_frame();
    {
        let (mut live, _guard) = pane_runtime_harness(pane(), theme.clone(), &mut producer);
        let (w, h) = live.physical_size();
        let data_px = non_background_pixels(&live.framebuffer_rgba(), w, h);
        assert!(
            data_px > DATA_PIXEL_FLOOR,
            "[dt-databearing-7 E1] {pane_name} ({theme_name}) must render data-bearing content \
             (≥1 data row from the real producer ring), not a blank surface. \
             non_background_pixels={data_px}, floor={DATA_PIXEL_FLOOR}. (If RED: the producer \
             frame did not populate the ring, or the pane read an empty ring.)"
        );
    }
    // The golden renders the checked-in scene (common::ring_fixture).
    let scene = common::ring_fixture::capture_or_load("p4_9_11_scene");
    // The checked-in producer values name the live, actually read cell.
    let live_id = {
        let rt = producer.app().runtime(producer.window_id()).unwrap();
        let arena = rt.arena();
        (arena.get(rt.root().unwrap()).unwrap() as &dyn std::any::Any)
            .downcast_ref::<SignalRoot>()
            .unwrap()
            .dirty_src
            .id()
            .as_u64()
    };
    let _scene_guard = if pane_name == "signal_graph" {
        Some(common::ring_fixture::replay_with_live_signal(
            &scene,
            common::ring_fixture::paint_written_signal(&scene).unwrap(),
            live_id,
        ))
    } else {
        common::ring_fixture::replay(&scene);
        None
    };
    let (mut harness, _guard) = pane_runtime_harness(pane(), theme, &mut producer);
    let (w, h) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let data_px = non_background_pixels(&rgba, w, h);
    assert!(
        data_px > DATA_PIXEL_FLOOR,
        "[dt-databearing-7 E1] {pane_name} ({theme_name}) must render the fixture scene's rows, \
         not a blank surface. non_background_pixels={data_px}, floor={DATA_PIXEL_FLOOR}."
    );

    // Enforced golden (never `let _ =`). RED-on-disk-first: no committed PNG →
    // GoldenError::Missing until UPDATE_GOLDENS=1 captures the confirmed render.
    let name = format!("p4_9_11_data/{pane_name}/data_bearing_{theme_name}");
    if let Err(e) = harness.check_golden(&name, GoldenMode::LocalChange) {
        panic!(
            "[dt-databearing-7 E1] {name} PNG golden mismatch/missing — regenerate with \
             `UPDATE_GOLDENS=1 cargo test -p openapp-devtools --features devtools,widget-body \
             --test p4_9_11_data_bearing_contrast`. Error: {e}"
        );
    }

    (rgba, w, h)
}

/// E2 — assert the populated rows render at ≥4.5:1 fg/bg contrast in `theme`,
/// paired with a text-presence check so a uniform/misplaced region fails as
/// "no text" rather than a silent pass (the P4.9.8 application pattern, D3).
fn assert_rows_legible(rgba: &[u8], w: u32, h: u32, region: Rect, ctx: &str) {
    let png = framebuffer_to_png(w, h, rgba);

    // DevTools rows use the fixed Graphite light-ink palette under either host appearance.
    let expected_fg_is_dark = false;
    if let Err(e) = assert_pixels_present_in_region(&png, region, expected_fg_is_dark, 20) {
        panic!(
            "[dt-databearing-7 E2] {ctx}: data-row text NOT structurally present in the sampled \
             populated-row region — {e}. Either no rows rendered there OR the row text blends into \
             its background (dark-on-dark / light-on-light) — the v22ld-1 defect class for the \
             DevTools row stack."
        );
    }
    match region_contrast_ratio(&png, region) {
        Ok(ratio) => assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[dt-databearing-7 E2] {ctx}: populated data rows must render at ≥{WCAG_AA_NORMAL_TEXT}:1 \
             fg/bg contrast (WCAG AA); got {ratio:.2}:1. A populated pane rendering dark-on-dark \
             FAILS here where the (dark-only) golden + the rows>=2 structural guard stay GREEN — \
             the data-bearing analogue of v22ld-1. Per D8: if a genuine current shortfall, leave \
             honestly-RED with the literal `[Phase 4.9 → follow-on UX-fix card]` label, do NOT \
             lower the threshold."
        ),
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
            "[dt-databearing-7 E2] {ctx}: populated-row region is a SINGLE luminance cluster (mean \
             L={mean_luminance:.3}) — either no row text rendered or fg == bg (the dark-on-dark \
             collapse). A single cluster is a FAIL, never a pass."
        ),
        Err(e) => panic!("[dt-databearing-7 E2] {ctx}: contrast helper failed unexpectedly: {e}"),
    }
}

// ════════════════════════════════════════════════════════════════════════
//  E1 — data-bearing goldens (event_log + signal_graph × light/dark)
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ENV: UPDATE_GOLDENS=1
// SEAM-WITNESS-REVERT-ARM: RED-on-disk-first (no committed PNG → GoldenError::Missing; the non_background_pixels data pre-check is RED until the producer frame populates the ring). Mutate a committed populated PNG → RED; revert the pane's data-row paint → RED.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=EventLogPane + SignalGraphPaneWidget rendered through the production runtime under Theme::light() AND Theme::dark() against a ring populated by a real P4.4.6-shape producer frame — enforced (never `let _ =`) data-bearing PNG golden, gated on non_background_pixels ≥ floor (dt-databearing-7 E1 — the 2 missing production-producer panes + the light-theme corpus the dark-only p4_4_6 corpus lacks)
#[test]
fn data_bearing_goldens_event_log_signal_graph_both_themes() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for (theme_dark, tname) in [(false, "light"), (true, "dark")] {
            let theme = if theme_dark {
                Theme::dark()
            } else {
                Theme::light()
            };
            let _ = data_bearing_golden_and_capture(
                || openapp_widget::build_arena::paint_build(EventLogPane::new),
                "event_log",
                theme.clone(),
                tname,
            );
            let _ = data_bearing_golden_and_capture(
                || {
                    openapp_widget::build_arena::paint_build(|| {
                        SignalGraphPaneWidget::new(openapp_platform::WindowId::MAIN, true)
                    })
                },
                "signal_graph",
                theme,
                tname,
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  E2 — per-row legible contrast (both themes)
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: mutate a data row's fg color toward its bg (collapse the contrast) → E2 RED. The current rows>=2 structural guard + the dark-only golden stay GREEN under a dark-on-dark regression — that overclaim IS dt-databearing-7.
// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=ship-gate; mechanism=populated data-row region of EventLogPane + SignalGraphPaneWidget (real producer frame, runtime-composited) sampled via region_contrast_ratio (cite P4.9.8 D3) asserts ≥4.5:1 fg/bg WCAG AA in BOTH light and dark themes — a populated pane rendering dark-on-dark FAILS where the dark-only golden passes (dt-databearing-7 E2, the v22ld-1 magnet on populated rows)
#[test]
fn data_bearing_rows_legible_contrast_both_themes() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        for (theme_dark, tname) in [(false, "light"), (true, "dark")] {
            let theme = if theme_dark {
                Theme::dark()
            } else {
                Theme::light()
            };

            // EventLog rows.
            let mut producer = drive_producer_frame();
            let (mut h_ev, _g) = pane_runtime_harness(
                openapp_widget::build_arena::paint_build(EventLogPane::new),
                theme.clone(),
                &mut producer,
            );
            let (w, h) = h_ev.physical_size();
            let ev_rgba = h_ev.framebuffer_rgba();
            assert!(
                non_background_pixels(&ev_rgba, w, h) > DATA_PIXEL_FLOOR,
                "[dt-databearing-7 E2] EventLogPane ({tname}) must be populated before the contrast \
                 sample."
            );
            let body = common::event_log_probe::scroll_body_bounds(
                h_ev.app().runtime(h_ev.window_id()).unwrap(),
            );
            let scale = (w / DEFAULT_SIZE.width as u32).max(1) as f32;
            let region = Rect::new(
                (body.origin.x + 8.0) * scale,
                (body.origin.y + 2.0) * scale,
                (body.size.width - 16.0) * scale,
                body.size.height.min(80.0) * scale,
            );
            assert_rows_legible(&ev_rgba, w, h, region, &format!("EventLogPane {tname}"));

            // SignalGraph rows.
            let mut producer = drive_producer_frame();
            let (mut h_sg, _g) = pane_runtime_harness(
                openapp_widget::build_arena::paint_build(|| {
                    SignalGraphPaneWidget::new(openapp_platform::WindowId::MAIN, true)
                }),
                theme.clone(),
                &mut producer,
            );
            let sg_rgba = h_sg.framebuffer_rgba();
            assert!(
                non_background_pixels(&sg_rgba, w, h) > DATA_PIXEL_FLOOR,
                "[dt-databearing-7 E2] SignalGraphPaneWidget ({tname}) must be populated before the \
                 contrast sample."
            );
            assert_rows_legible(
                &sg_rgba,
                w,
                h,
                populated_row_region((w / DEFAULT_SIZE.width as u32).max(1)),
                &format!("SignalGraphPaneWidget {tname}"),
            );
        }
    });
}

/// The pane under the root palette scope (w5-117: the root is the door's scope).
fn palette_child(rt: &openapp_widget::Runtime) -> openapp_widget::WidgetId {
    let mut children = Vec::new();
    rt.arena()
        .get(rt.root().expect("root"))
        .expect("the palette scope")
        .children(&mut children);
    *children.first().expect("the palette scope holds the pane")
}
