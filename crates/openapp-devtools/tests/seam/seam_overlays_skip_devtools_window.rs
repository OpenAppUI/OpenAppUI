//! P4.27d fix1 — §15.7 BINDING witness: `paint_devtools_overlays` MUST
//! skip its painter mutations when `ctx.window_id ==
//! devtools_opened_window_id()`.
//!
//! # Why this test exists
//!
//! Discovered by P4.27d cold verifier `a813f181c7dbf4962` (2026-05-20).
//! The maker's overlay paint hook ran in `Runtime::paint` without
//! window-id discrimination — both the inspected window's `Runtime`
//! AND the DevTools window's `Runtime` invoked `paint_devtools_overlays`.
//! When the user toggled "Show FPS overlay" in the FrameFlameGraph pane
//! chrome, the FPS bars would render in BOTH windows — a §15.7 BINDING
//! violation (ARCH §15.7 + P4.27d card binding contract #1: "overlays
//! paint into the INSPECTED window. They are NOT painted into the
//! DevTools window").
//!
//! Fix at `crates/openapp-devtools/src/inner/overlays.rs::paint_devtools_overlays`:
//!
//! ```ignore
//! if let Some(devtools_id) = crate::inner::window::devtools_opened_window_id() {
//!     if ctx.window_id == Some(devtools_id) {
//!         return;
//!     }
//! }
//! ```
//!
//! Plumbed via `PaintCtx::with_window_id(window_id)` set by
//! `Runtime::paint` to its own `self.window_id`.
//!
//! # What this test pins
//!
//! Mirrors the `p4_26m_red_overlays_render` mechanism-witness pattern:
//! constructs `PaintCtx` directly, invokes the public
//! `openapp_devtools::overlays::paint_devtools_overlays` callback, and
//! counts `widget::paint` SpanEnter records with `widget_kind="FpsOverlay"`
//! in the subscriber ring.
//!
//! 1. **Gate ACTIVE for DevTools window:** with `ctx.window_id =
//!    Some(devtools_opened_window_id())`, 10 paint passes emit ZERO
//!    `widget_kind="FpsOverlay"` SpanEnter records — the §15.7 gate
//!    short-circuits the callback before any painter touch or trace
//!    emission.
//!
//! 2. **Gate PASS-THROUGH for non-DevTools window:** with
//!    `ctx.window_id = Some(other_id)` (a synthetic raw-99 WindowId
//!    distinct from the DevTools id), 10 paint passes emit ≥10
//!    `widget_kind="FpsOverlay"` SpanEnter records — confirms the gate
//!    is not over-eager (skipping ALL paints).
//!
//! # Pre-fix1 vs post-fix1 behavior
//!
//! - PRE-FIX1: assertion #1 FAILS (delta > 0 — the gate doesn't exist).
//! - POST-FIX1: both assertions PASS.

use openapp_devtools::{install_devtools_with, open_devtools_window, DevToolsConfig};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::{PaintCtx, WidgetArena};
use std::num::NonZeroU64;

const SURFACE_W: i32 = 600;
const SURFACE_H: i32 = 400;

fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    build_test_painter(surface)
}

/// Stateless placeholder so we have a WidgetId in the arena (PaintCtx
/// requires a non-zero WidgetId argument).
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

/// Count `widget::paint` SpanEnter records with `widget_kind == kind`
/// in the global subscriber ring.
fn count_paint_with_kind(kind: &str) -> usize {
    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .filter(|r| r.kind == TraceKind::SpanEnter && r.name == "widget::paint")
            .filter(|r| {
                r.fields.iter().any(|(k, v)| {
                    k == "widget_kind" && matches!(v, OwnedFieldValue::Str(s) if s == kind)
                })
            })
            .count()
    })
    .unwrap_or(0)
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=paint_devtools_overlays skips painter mutations when ctx.window_id matches devtools_opened_window_id (§15.7 BINDING gate enforced via P4.27d fix1)
#[test]
fn paint_devtools_overlays_skips_when_ctx_window_id_equals_devtools_window_id() {
    let _dispatcher_guard =
        openapp_platform::window::install_production_dispatcher_for_test_support();
    openapp_platform::window::take_open_window_request_count_for_test_support();

    let body = || openapp_widget::WidgetApp::root(openapp_widgets::text("hello"));
    let app = openapp_widget::WidgetApp::new(body);
    let _harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    let handle = install_devtools_with(DevToolsConfig::default());
    open_devtools_window(handle, openapp_platform::WindowId::MAIN).expect("open");

    let devtools_id = openapp_devtools::devtools_opened_window_id()
        .expect("devtools_opened_window_id is Some after open_devtools_window");

    openapp_devtools::set_fps_overlay_enabled(true);
    openapp_devtools::set_hit_test_overlay_enabled(true);

    let theme = theme_for(false);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

    // ── Phase 1: DevTools window (gate should ACTIVATE) ──
    let baseline = count_paint_with_kind("FpsOverlay");
    let mut painter = make_painter();
    for _ in 0..10 {
        // Explicit detached native frame; no mounted owner or default viewport.
        let viewport = openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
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
    let after_devtools = count_paint_with_kind("FpsOverlay");
    let devtools_delta = after_devtools - baseline;

    assert_eq!(
        devtools_delta, 0,
        "[P4.27d fix1] §15.7 BINDING: paint_devtools_overlays must emit ZERO \
         widget::paint(widget_kind=\"FpsOverlay\") records when \
         ctx.window_id == devtools_opened_window_id ({devtools_id:?}). \
         Got {devtools_delta} emits over 10 passes — the gate is not active."
    );

    // ── Phase 2: non-DevTools window control (gate should PASS THROUGH) ──
    let inspected_id = openapp_platform::WindowId::from_raw(NonZeroU64::new(99).expect("non-zero"));
    assert_ne!(
        inspected_id, devtools_id,
        "test invariant: synthetic inspected_id must differ from devtools_id"
    );

    let before_inspected = count_paint_with_kind("FpsOverlay");
    let mut painter2 = make_painter();
    for _ in 0..10 {
        // Explicit detached native frame; no mounted owner or default viewport.
        let viewport = openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
        let fixture = openapp_widget::NativeOverlayFixture::new(inspected_id, viewport)
            .widget_bounds(vec![(widget_id, viewport)]);
        fixture.paint(
            &mut painter2,
            &theme,
            &openapp_style::Theme::light(),
            openapp_devtools::overlays::paint_devtools_overlays,
        );
    }
    let _ = drain_test_painter(painter2);
    let after_inspected = count_paint_with_kind("FpsOverlay");
    let inspected_delta = after_inspected - before_inspected;

    assert!(
        inspected_delta >= 10,
        "[P4.27d fix1] §15.7 BINDING gate (control): paint_devtools_overlays MUST \
         emit ≥10 widget::paint(widget_kind=\"FpsOverlay\") records when \
         ctx.window_id is NOT the DevTools window. Got {inspected_delta} emits \
         over 10 passes — the gate is over-eager (skipping ALL paints, not just \
         DevTools-window paints)."
    );

    openapp_devtools::set_fps_overlay_enabled(false);
    openapp_devtools::set_hit_test_overlay_enabled(false);
}
