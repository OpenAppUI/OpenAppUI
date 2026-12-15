//! AP#15 diagnostic-first audit — FPS-overlay silent-break.
//!
//! # User-reported defect
//!
//! "When I click for example show FPS overlay on the flame graph tab,
//!  the button registers and looks good though nothing happens." —
//! and after the inspected (counter) window gets a separate OS event
//! triggering a repaint, the overlay STILL doesn't appear.
//!
//! # Audit shape
//!
//! Originally five hypotheses (H1..H5) + secret HX + cross-window-gap
//! H6, each tested with a discriminating assertion. The first
//! hypothesis whose test FAILS is the break.
//!
//! - H1: Toggle Signal write doesn't reach the thread-local.
//! - H2: `poll_devtools_overlay_paint` is never called from inspected
//!   runtime's paint pass.
//! - H3: §15.7 BINDING gate is over-aggressive (skips ALL paints, not
//!   just DevTools-window paints).
//! - H4: Overlay paints but produces no visible pixels.
//! - H5: `FpsOverlay::paint` is a stub (returns without painting).
//! - HX: Runtime's WidgetBounds sidecar isn't populated for root.
//! - H6: Cross-window repaint gap — the chip-click handler runs in
//!   DevTools window's runtime; its `ctx.request_repaint()` flips
//!   ONLY that runtime's `needs_redraw` flag. The inspected (MAIN)
//!   runtime is never notified.
//!
//! # Provenance
//!
//! Originally written 2026-05-25 as an AP#15 audit at SHA `e14e342`
//! asserting the BROKEN cross-window-repaint state. P4.2.0b inverted
//! H6 from broken-state assertion to fixed-state assertion via a
//! cross-window fan-out broadcast. **P4.2.4 then deleted both the
//! `needs_redraw` band-aid AND the broadcast; H6 is now rewritten to
//! witness that the overlay-toggle Widget's paired `Signal<bool>`
//! write reaches `openapp_signals::SignalRuntime::has_pending()` (the
//! canonical one-state wake path — ARCH §12.2), which is what wakes
//! the inspected runtime.** The other H* tests pin chain components
//! that were already correct and stay green.
//!
//! # Discipline
//!
//! - H6 is band-aid-immune: it asserts `SignalRuntime::has_pending()`
//!   (the dirty-work channel), NOT `NextWake::Soon` (band-aid-shaped)
//!   nor the deleted `needs_redraw` flag / cross-window broadcast.
//! - Uses HeadlessHarness through-runtime for H2/H3 (the production-
//!   identical paint path).
//! - Tests panic-on-failure (the test runner reports the line).

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_devtools_with, open_devtools_window, DevToolsConfig, DevToolsRoot, DevToolsSubscriber,
    FrameFlameGraphPane,
};
use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_style::{ComputedStyle, Theme};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::{PaintCtx, WidgetApp, WidgetArena};
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 600;
const SURFACE_H: i32 = 400;

const TAB_FLAME_GRAPH: usize = 1;

fn theme_for(is_dark: bool) -> ComputedStyle {
    let theme_obj = if is_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    openapp_style::cascade(
        &ComputedStyle::root_default(),
        &openapp_style::Style::default()
            .with_background(theme_obj.background)
            .with_color(theme_obj.on_background),
    )
}

fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    build_test_painter(surface)
}

/// Stateless placeholder so PaintCtx has a non-zero WidgetId.
struct PlaceholderWidget;
impl openapp_widget::Renderable for PlaceholderWidget {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlaceholderWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _: &mut openapp_widget::EventCtx<'_>,
        _: &openapp_platform::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "PlaceholderWidget"
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        None
    }
}

fn count_widget_paint_with_kind(sub: &DevToolsSubscriber, widget_kind: &str) -> usize {
    sub.records()
        .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
        .filter(|r| {
            r.fields.iter().any(|(k, v)| {
                k == "widget_kind" && matches!(v, OwnedFieldValue::Str(s) if s == widget_kind)
            })
        })
        .count()
}

fn count_fill_rect_calls(painter: &openapp_paint::SkiaPainter<'_>) -> usize {
    // Test painter doesn't track call counts; we use widget::paint
    // events as a proxy. Fall through — call sites count overlay
    // paint events directly.
    let _ = painter;
    0
}

// ─── H1 — Toggle Signal write reaches the thread-local? ──────────────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H1 — clicking the FrameFlameGraphPane FPS chip must flip the thread-local fps_overlay_enabled flag to true (in addition to the per-pane Signal<bool>)
#[test]
fn ap15_h1_chip_click_updates_thread_local_fps_flag() {
    on_main(|| {
        // Known starting state.
        openapp_devtools::set_fps_overlay_enabled(false);
        let _ = install_devtools_with(DevToolsConfig::default());

        // P4.7.9a-1: under the HYBRID SplitView all five core panes paint
        // every frame; FrameFlameGraph is the leading region. No
        // set_active_tab needed to make its chip hittable.
        let app = openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        }));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = harness.tick(); // populate last_painted_bounds + pane WidgetBounds

        let before = openapp_devtools::fps_overlay_enabled();
        assert!(
            !before,
            "[AP#15 H1] precondition: thread-local fps_overlay_enabled must be false"
        );

        // Read the same responsive chip geometry used by paint and hit testing.
        let click_pos = {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let ids = runtime.find(openapp_platform::query::Query::type_name(
                "FrameFlameGraphPane",
            ));
            assert_eq!(ids.len(), 1, "one shown flame pane owns the FPS chip");
            let id = ids[0];
            let arena = runtime.arena();
            let pane = (arena.get(id).expect("pane resolves") as &dyn std::any::Any)
                .downcast_ref::<openapp_devtools::FrameFlameGraphPane>()
                .expect("real flame pane");
            let chip = pane.fps_toggle_chip_rect();
            let center = Point::new(
                chip.origin.x + chip.size.width / 2.0,
                chip.origin.y + chip.size.height / 2.0,
            );
            runtime
                .with_geometry_frame_for_test(id, |frame| pane.native_point_for_test(frame, center))
                .flatten()
                .expect("live FPS chip owner must project its local center to native space")
        };
        let result = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: click_pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.tick();

        let after = openapp_devtools::fps_overlay_enabled();
        // Restore baseline before asserting.
        openapp_devtools::set_fps_overlay_enabled(false);

        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[AP#15 H1] chip MouseDown must return Handled (got {result:?})"
        );
        assert!(
            after,
            "[AP#15 H1] CONFIRMED: chip click did NOT flip the thread-local \
             fps_overlay_enabled flag (overlays::fps_overlay_enabled() = false \
             after click). Expected: true. — Diagnosis: \
             set_fps_overlay_enabled is missing the thread-local write."
        );
    });
}

// ─── H2 — `paint_devtools_overlays` is invoked during inspected paint? ──

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H2 — Runtime::paint of the inspected (MAIN) window must invoke paint_devtools_overlays once per frame (after step 8 per ARCH §15.7). Verified by counting widget::paint(widget_kind="FpsOverlay") records emitted via the through-runtime tick path.
#[test]
fn ap15_h2_inspected_runtime_paint_invokes_overlay_callback() {
    on_main(|| {
        openapp_devtools::set_fps_overlay_enabled(false);
        let _ = install_devtools_with(DevToolsConfig::default());

        // Construct the app body. Use DevToolsRoot as the body for
        // the MAIN window (matches the existing seam-test shape).
        // This means the harness paints DevToolsRoot into MAIN.
        let root = openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        });
        root.set_active_tab(TAB_FLAME_GRAPH);
        let app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = harness.tick(); // warmup

        // Enable the FPS overlay directly via the thread-local.
        openapp_devtools::set_fps_overlay_enabled(true);

        // Snapshot baseline count.
        let before = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        // Drive 10 inspected-window paint passes via the canonical
        // harness tick path.
        for _ in 0..10 {
            let _ = harness.tick();
        }

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        // Restore baseline before assertions.
        openapp_devtools::set_fps_overlay_enabled(false);

        let delta = after.saturating_sub(before);
        assert!(
            delta >= 10,
            "[AP#15 H2] CONFIRMED: paint_devtools_overlays is NOT being \
             invoked from Runtime::paint of MAIN runtime — expected ≥10 \
             widget::paint(widget_kind=\"FpsOverlay\") records across 10 \
             ticks; got delta={delta} (before={before}, after={after}). \
             — Diagnosis: the overlay-paint callback installation at \
             window.rs:371 didn't take effect, or poll_devtools_overlay_paint \
             at runtime.rs:5648 is skipped, or the §15.7 gate is over-eager."
        );
    });
}

// ─── H3a — §15.7 gate skips DevTools window correctly ──────────────────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H3a — §15.7 BINDING gate: with ctx.window_id == devtools_opened_window_id(), paint_devtools_overlays MUST short-circuit and emit ZERO widget::paint records. (Same shape as seam_overlays_skip_devtools_window.rs — duplicated here so the audit runs the gate-active case under the same harness.)
#[test]
fn ap15_h3a_gate_skips_devtools_window() {
    on_main(|| {
        let _dispatcher_guard =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        openapp_platform::window::take_open_window_request_count_for_test_support();

        let body = || WidgetApp::root(openapp_widgets::text("hello"));
        let app = WidgetApp::new_once(body);
        let _harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        let handle = install_devtools_with(DevToolsConfig::default());
        open_devtools_window(handle, _harness.window_id()).expect("open");

        let devtools_id = openapp_devtools::devtools_opened_window_id()
            .expect("devtools_opened_window_id is Some after open_devtools_window");

        openapp_devtools::set_fps_overlay_enabled(true);

        let theme = theme_for(false);
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

        let baseline = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        let mut painter = make_painter();
        for _ in 0..10 {
            // Explicit detached native frame; no mounted owner or default viewport.
            let viewport =
                openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
            let fixture = openapp_widget::NativeOverlayFixture::new(devtools_id, viewport)
                .widget_bounds(vec![(widget_id, viewport)]);
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let _ = drain_test_painter(painter);

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);
        let delta = after - baseline;

        openapp_devtools::set_fps_overlay_enabled(false);

        assert_eq!(
            delta, 0,
            "[AP#15 H3a] §15.7 gate is NOT active for DevTools window: \
             expected ZERO FpsOverlay paint emits; got {delta} over 10 passes."
        );
    });
}

// ─── H3b — §15.7 gate does NOT skip the inspected window ──────────────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H3b — §15.7 BINDING gate control: with ctx.window_id == some-other-window-id (NOT the devtools window), paint_devtools_overlays MUST proceed and emit ≥10 FpsOverlay records — pins the gate is not over-eager.
#[test]
fn ap15_h3b_gate_does_not_skip_inspected_window() {
    on_main(|| {
        let _dispatcher_guard =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        openapp_platform::window::take_open_window_request_count_for_test_support();

        let body = || WidgetApp::root(openapp_widgets::text("hello"));
        let app = WidgetApp::new_once(body);
        let _harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        let handle = install_devtools_with(DevToolsConfig::default());
        open_devtools_window(handle, _harness.window_id()).expect("open");

        let devtools_id = openapp_devtools::devtools_opened_window_id()
            .expect("devtools_opened_window_id is Some after open_devtools_window");

        // Synthetic inspected_id distinct from devtools_id.
        let inspected_id = WindowId::from_raw(NonZeroU64::new(99).expect("non-zero"));
        assert_ne!(inspected_id, devtools_id, "test invariant");

        openapp_devtools::set_fps_overlay_enabled(true);

        let theme = theme_for(false);
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

        let baseline = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        let mut painter = make_painter();
        for _ in 0..10 {
            // Explicit detached native frame; no mounted owner or default viewport.
            let viewport =
                openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
            let fixture = openapp_widget::NativeOverlayFixture::new(inspected_id, viewport)
                .widget_bounds(vec![(widget_id, viewport)]);
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let _ = drain_test_painter(painter);

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);
        let delta = after - baseline;

        openapp_devtools::set_fps_overlay_enabled(false);

        assert!(
            delta >= 10,
            "[AP#15 H3b] §15.7 gate is OVER-EAGER (skips ALL paints): expected \
             ≥10 FpsOverlay emits when ctx.window_id != devtools_id; got {delta}."
        );
    });
}

// ─── H4 — Overlay paint emits actual painter.fill_rect calls? ─────────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H4 — FpsOverlay::paint with enabled=true + 60 synthetic frames + a non-zero viewport MUST call painter.fill_rect at least once (bars + reference line). Probed via the SkiaPainter's underlying canvas: we measure pixel-byte changes against a known backdrop.
#[test]
fn ap15_h4_overlay_paint_emits_visible_pixels() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Populate the global subscriber with synthetic 60Hz frames
        // so FpsOverlay::bars returns ≥60 durations.
        let dur_ns = 16_666_666_u64;
        for i in 0..60 {
            let id = openapp_trace::__alloc_span_id();
            openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
                id,
                parent: None,
                name: "frame",
                fields: &[],
                wall_time_ns: 1_000_000_000 + i * dur_ns,
            });
            openapp_trace::__dispatch(openapp_trace::Trace::SpanExit {
                id,
                duration_ns: dur_ns,
            });
        }

        openapp_devtools::set_fps_overlay_enabled(true);

        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
        let mut painter = build_test_painter(surface);

        // Fill backdrop in known gray.
        painter.fill_rect(
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
            &Paint::Solid(Color::rgba(0x80, 0x80, 0x80, 0xFF)),
        );

        let theme = theme_for(false);
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

        let bounds: Vec<(
            openapp_geo::WidgetId,
            openapp_geo::space::Rect<openapp_geo::space::Window>,
        )> = vec![(
            widget_id,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
        )];

        {
            // Explicit detached native frame; no mounted owner or default viewport.
            let viewport = bounds
                .iter()
                .find(|(id, _)| *id == widget_id)
                .expect("native fixture root")
                .1;
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                viewport,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect());
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }

        let final_surface = drain_test_painter(painter).expect("surface");
        openapp_devtools::set_fps_overlay_enabled(false);

        // Read the final surface; count pixels that differ from the
        // gray backdrop. If the overlay painted anything, there must
        // be ≥1 non-gray pixel.
        //
        // FPS overlay anchors top-right: bars occupy roughly
        // [SURFACE_W - 250, 10 .. SURFACE_W - 10, 80]. Sample that
        // region.
        let mut surf = final_surface;
        let mut buffer = vec![0u8; (SURFACE_W * SURFACE_H * 4) as usize];
        let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let read_ok = surf.read_pixels(
            &info,
            &mut buffer,
            (SURFACE_W * 4) as usize,
            skia_safe::IPoint::new(0, 0),
        );
        assert!(read_ok, "[AP#15 H4] read_pixels must succeed");

        let mut non_gray_pixel_count = 0usize;
        for chunk in buffer.chunks_exact(4) {
            // BGRA8888 layout (skia n32_premul). Gray backdrop = (0x80, 0x80, 0x80, 0xFF).
            // Detect any pixel whose RGB differs significantly from 0x80.
            let b = chunk[0];
            let g = chunk[1];
            let r = chunk[2];
            let a = chunk[3];
            if (r as i16 - 0x80).abs() > 16
                || (g as i16 - 0x80).abs() > 16
                || (b as i16 - 0x80).abs() > 16
                || a != 0xFF
            {
                non_gray_pixel_count += 1;
            }
        }

        assert!(
            non_gray_pixel_count >= 50,
            "[AP#15 H4] CONFIRMED: FpsOverlay::paint with enabled=true + \
             60 frame durations + a full-surface viewport emitted only \
             {non_gray_pixel_count} non-gray pixels (expected ≥50: bars + \
             reference line). — Diagnosis: paint body is a stub OR \
             paints transparent OR clips off-screen."
        );
    });
}

// ─── H5 — `FpsOverlay::paint` body — static inspection ────────────────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=H5 — FpsOverlay::paint body must NOT be a stub. With enabled=true + 60 synthetic frames, the function must (a) call painter.fill_rect repeatedly for bars, (b) call painter.fill_rect for the reference line, (c) emit a widget::paint SpanEnter with widget_kind="FpsOverlay", AND (d) emit an "fps_overlay::reading" event. We verify (c) + (d) via the trace ring (the production observability surface).
#[test]
fn ap15_h5_fps_overlay_paint_is_not_a_stub() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Populate synthetic frames so the bars vec is non-empty.
        let dur_ns = 16_666_666_u64;
        for i in 0..60 {
            let id = openapp_trace::__alloc_span_id();
            openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
                id,
                parent: None,
                name: "frame",
                fields: &[],
                wall_time_ns: 1_000_000_000 + i * dur_ns,
            });
            openapp_trace::__dispatch(openapp_trace::Trace::SpanExit {
                id,
                duration_ns: dur_ns,
            });
        }

        openapp_devtools::set_fps_overlay_enabled(true);

        let before_paint = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        let before_event = openapp_devtools::with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::Event && r.name == "fps_overlay::reading")
                .count()
        })
        .unwrap_or(0);

        let mut painter = make_painter();
        let theme = theme_for(false);
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

        let bounds: Vec<(
            openapp_geo::WidgetId,
            openapp_geo::space::Rect<openapp_geo::space::Window>,
        )> = vec![(
            widget_id,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
        )];

        {
            // Explicit detached native frame; no mounted owner or default viewport.
            let viewport = bounds
                .iter()
                .find(|(id, _)| *id == widget_id)
                .expect("native fixture root")
                .1;
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                viewport,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect());
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let _ = drain_test_painter(painter);

        let after_paint = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        let after_event = openapp_devtools::with_current_subscriber(|sub| {
            sub.records()
                .filter(|r| r.kind == TraceKind::Event && r.name == "fps_overlay::reading")
                .count()
        })
        .unwrap_or(0);

        openapp_devtools::set_fps_overlay_enabled(false);

        let paint_delta = after_paint - before_paint;
        let event_delta = after_event - before_event;
        assert!(
            paint_delta >= 1,
            "[AP#15 H5] CONFIRMED stub: no widget::paint(FpsOverlay) emitted."
        );
        assert!(
            event_delta >= 1,
            "[AP#15 H5] CONFIRMED stub: no fps_overlay::reading event emitted \
             (paint body did not reach the reading-emission code path)."
        );
    });
}

// ─── HX — Independent witness: ctx.widget_bounds attachment ────────────
//
// The runtime attaches `ctx.widget_bounds = Some(&self.bounds)` at
// runtime.rs:5646 just before calling poll_devtools_overlay_paint.
// `paint_devtools_overlays` then computes the overlay viewport via
// `ctx.widget_bounds(ctx.widget_id).unwrap_or(default 1x1)`. If the
// sidecar is NOT populated for `ctx.widget_id` (the runtime's root),
// the viewport falls through to a 1×1 default — and the bars render
// at width 0 (no visible pixels), giving the user-reported "nothing
// happens" symptom even though all other links pass.
//
// This is a "secret H6" — the inspected runtime's WidgetBounds is
// populated by `paint_subtree` for each widget that participates in
// layout. Is the root's bounds in the sidecar at the moment
// poll_devtools_overlay_paint runs?

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=HX — after a full Runtime::paint pass (via harness.tick), the runtime's WidgetBounds sidecar MUST contain a non-zero rect for the runtime's root widget id (the overlay-paint callback's viewport-resolution target). Probed via the harness's runtime accessor.
#[test]
fn ap15_hx_runtime_bounds_sidecar_populated_for_root_after_tick() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        // Use a real DevToolsRoot + active FlameGraph tab (the
        // canonical "chip click" scenario).
        let root = openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        });
        root.set_active_tab(TAB_FLAME_GRAPH);
        let app =
            openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Two ticks so layout + paint definitively populate the
        // sidecar.
        let _ = harness.tick();
        let _ = harness.tick();

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let root_id = runtime.root().expect("root pinned");

        // Probe: paint_devtools_overlays uses
        // `ctx.widget_bounds(ctx.widget_id)` — the production path
        // sets `ctx.widget_id` to the runtime's root just before the
        // overlay callback (runtime.rs:5436 restores
        // `ctx.widget_id = root`). So the sidecar must have a
        // non-zero rect at root_id.
        //
        // We probe via `Runtime::bounds_for_test_support`-style
        // accessor if it exists; if not, this test documents the
        // pre-condition.
        //
        // No direct accessor — use the runtime's `bounds_for_test_support`
        // (returns &WidgetBounds), then call .get(root_id) on it.
        let bounds_sidecar = runtime.bounds_for_test_support();
        match bounds_sidecar.get(root_id) {
            Some(rect) => {
                assert!(
                    rect.size.width > 0.0 && rect.size.height > 0.0,
                    "[AP#15 HX] CONFIRMED: runtime's WidgetBounds for root \
                     has ZERO size after 2 ticks (rect={rect:?}); the \
                     overlay viewport will fall through to 1×1 default \
                     — bars render at width 0."
                );
            }
            None => panic!(
                "[AP#15 HX] CONFIRMED: runtime's WidgetBounds sidecar has \
                 NO entry for root_id after 2 ticks; poll_devtools_overlay_paint's \
                 ctx.widget_bounds(ctx.widget_id) returns None and falls back \
                 to 1×1 default viewport — FPS bars render at width 0."
            ),
        }
    });
}

// ─── Bonus — direct probe of poll_devtools_overlay_paint return ───────

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=Direct probe — after install_devtools, openapp_widget::poll_devtools_overlay_paint MUST return true (a callback IS installed).
#[test]
fn ap15_h2_companion_poll_returns_true_after_install() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let theme = theme_for(false);
        let mut painter = make_painter();
        let mut arena = WidgetArena::new();
        let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

        // Explicit detached native frame; no mounted owner or default viewport.
        let viewport = openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
        let fixture =
            openapp_widget::NativeOverlayFixture::new(openapp_platform::WindowId::MAIN, viewport)
                .widget_bounds(vec![(widget_id, viewport)]);
        let was_invoked = fixture.paint(
            &mut painter,
            &theme,
            &openapp_style::Theme::light(),
            openapp_widget::poll_devtools_overlay_paint,
        );
        let _ = drain_test_painter(painter);

        assert!(
            was_invoked,
            "[AP#15 H2-companion] CONFIRMED: poll_devtools_overlay_paint \
             returned false even after install_devtools — the overlay \
             callback slot is NOT installed on the current thread. \
             (Diagnosis: install_devtools' install path at window.rs:371 \
             didn't run, or installed on a different thread.)"
        );
    });
}

// ─── Production-scenario witness: inspected MAIN paint w/ DevTools window open ───
//
// This is the canonical user-reported scenario:
//   - inspected app body (counter) mounted in MAIN runtime
//   - open_devtools_window has been called (DEVTOOLS_OPENED_WINDOW_ID is populated)
//   - FPS overlay enabled via the thread-local
//   - the inspected (MAIN) window is repainted via harness.tick
//
// EXPECTED: paint_devtools_overlays fires from MAIN runtime's paint pass,
// the §15.7 gate sees ctx.window_id = MAIN != devtools_id, gate passes
// through, FpsOverlay::paint emits its widget::paint(FpsOverlay) record
// AND pixel content visible above the counter body.

// SEAM-TEST-TAXONOMY: cell=ap15-audit; kind=mechanism-witness; mechanism=production scenario — inspected app body in MAIN window + DevTools window opened (DEVTOOLS_OPENED_WINDOW_ID populated) + fps_overlay_enabled=true must produce ≥10 widget::paint(FpsOverlay) records across 10 MAIN paint ticks through the production runtime path.
#[test]
fn ap15_production_scenario_inspected_main_paints_overlay_when_devtools_open() {
    on_main(|| {
        let _dispatcher_guard =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        openapp_platform::window::take_open_window_request_count_for_test_support();

        // INSPECTED app body — a plain text widget, NOT DevToolsRoot.
        // Matches the production "counter / inspected app" shape.
        let body = || WidgetApp::root(openapp_widgets::text("inspected app body"));
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Install DevTools AND open the DevTools window so
        // DEVTOOLS_OPENED_WINDOW_ID is populated (the production
        // condition that activates the §15.7 gate).
        let handle = install_devtools_with(DevToolsConfig::default());
        open_devtools_window(handle, harness.window_id()).expect("open");

        let devtools_id = openapp_devtools::devtools_opened_window_id()
            .expect("devtools_opened_window_id Some after open");

        // Sanity: in this harness, devtools_id is NOT WindowId::MAIN.
        assert_ne!(
            devtools_id,
            WindowId::MAIN,
            "[AP#15 prod-scenario] precondition: devtools_id must differ from MAIN"
        );

        // Warmup tick.
        let _ = harness.tick();

        // Enable the FPS overlay.
        openapp_devtools::set_fps_overlay_enabled(true);

        // Populate synthetic frames for the bars vec.
        let dur_ns = 16_666_666_u64;
        for i in 0..60 {
            let id = openapp_trace::__alloc_span_id();
            openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
                id,
                parent: None,
                name: "frame",
                fields: &[],
                wall_time_ns: 1_000_000_000 + i * dur_ns,
            });
            openapp_trace::__dispatch(openapp_trace::Trace::SpanExit {
                id,
                duration_ns: dur_ns,
            });
        }

        let before = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        // Drive 10 inspected (MAIN) window paints via the harness.
        for _ in 0..10 {
            let _ = harness.tick();
        }

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        openapp_devtools::set_fps_overlay_enabled(false);

        let delta = after.saturating_sub(before);
        assert!(
            delta >= 10,
            "[AP#15 prod-scenario] CONFIRMED: in the production scenario \
             (inspected body in MAIN + DevTools window OPEN + FPS overlay \
             enabled), the inspected MAIN window's paint pass emitted only \
             delta={delta} widget::paint(FpsOverlay) records across 10 ticks \
             (before={before}, after={after}). Expected ≥10. — \
             This reproduces the user's reported defect."
        );
    });
}

// ─── H6 — Overlay-toggle wake is Signal-driven (REWRITTEN at P4.2.4) ─
//
// Pre-P4.2.0b: the chip-click handler ran inside the DevTools window's
// Runtime, called `ctx.request_repaint()`, flipped ONLY the DevTools-
// runtime's `needs_redraw` flag; the inspected MAIN runtime was never
// notified → never repainted → overlay never appeared. P4.2.0b
// bandaged it with a `mark_all_runtimes_needs_redraw()` cross-window
// broadcast that woke every per-window runtime's `needs_redraw` flag.
//
// The shared Cell setter queues canonical pending paint for all receiving
// windows and bumps the existing epoch; there is no private needs_redraw flag.
// This witness pins has_pending and its settled precondition.
#[test]
fn ap15_h6_overlay_toggle_signal_write_sets_has_pending() {
    on_main(|| {
        use openapp_signals::{SignalRuntime, SignalScope};

        // Stand up a signal scope so the FrameFlameGraphPane's
        // scope-local `Signal<bool>` allocates + writes within it
        // (mirrors the production DevTools window's runtime scope).
        let scope = SignalScope::new();
        scope.run(|| {
            // The shared Cell setter queues the pending-work paint gate for
            // all receiving windows.
            // Band-aid-immune precondition: drain the dirty queue so the
            // post-toggle assertion observes ONLY the toggle's write
            // (mirrors the be40071 witnesses).
            SignalRuntime::flush();
            assert!(
                !SignalRuntime::has_pending(),
                "[H6 precondition] expected no pending signals after a \
                 flush; got pending=true."
            );

            // The real pane chip calls this sole shared setter.
            openapp_devtools::set_fps_overlay_enabled(true);

            // The band-aid-immune witness: the toggle's `Signal::set`
            // registered on the framework's OWN pending-work channel —
            // the channel the inspected runtime's `about_to_wait`
            // consults. No cross-window broadcast, no `needs_redraw`.
            let post_toggle_has_pending = SignalRuntime::has_pending();
            eprintln!(
                "[H6 diagnostic] post-toggle SignalRuntime::has_pending() = \
                 {post_toggle_has_pending}"
            );
            assert!(
                post_toggle_has_pending,
                "[H6 P4.2.4 verdict] SignalRuntime::has_pending() is FALSE \
                 after the FPS-overlay toggle Widget's \
                 set_fps_overlay_enabled. The toggle's paired \
                 Signal<bool> write did NOT reach the framework's \
                 one-state pending-work channel — the inspected window \
                 would not be scheduled to repaint the overlay. P4.2.4 \
                 deleted the cross-window broadcast on the premise that \
                 this Signal write covers the wake; that premise is \
                 broken if this assertion fails."
            );

            // Reset thread-local state for sibling tests.
            openapp_devtools::set_fps_overlay_enabled(false);
        });
    });
}

// Suppress unused-import warnings — kept in case future hypotheses need them.
#[allow(dead_code)]
fn _unused_imports_keepalive() {
    let _: Option<&FrameFlameGraphPane> = None;
    let _ = count_fill_rect_calls;
}
