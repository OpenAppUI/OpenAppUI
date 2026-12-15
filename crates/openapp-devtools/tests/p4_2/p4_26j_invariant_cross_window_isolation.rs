//! P4.26j Sub-deliverable D — Cross-window event/paint isolation.
//!
//! Multi-window scenario: a click/paint in window A must be attributed
//! by DevTools to window A ONLY — not window B + not both windows
//! simultaneously (ARCH §12.6 per-window state, §15.7 overlay
//! window-id gate).
//!
//! # What this test pins (rewritten — §15.7 mechanism witness)
//!
//! The prior shape of this test merely round-tripped explicit
//! `window_id` field values `[1, 2, 1]` through
//! `DevToolsSubscriber::on_trace` → `trace_to_owned_record`, which
//! copies the `fields` slice verbatim and never reads ANY window
//! state. That round-trip holds unconditionally — it is a
//! change-detector that does not exercise the real cross-window
//! discriminator and stays green even if the §15.7 gate is collapsed.
//!
//! This rewrite witnesses the DOCUMENTED §15.7 overlay gate
//! (`overlays.rs:785-789`): `paint_devtools_overlays` paints into the
//! INSPECTED window only, NEVER the DevTools window. We register a
//! DevTools window id (via `open_devtools_window` →
//! `devtools_opened_window_id()`), enable an overlay, then call
//! `paint_devtools_overlays` twice against two `PaintCtx` that differ
//! ONLY in `ctx.window_id`: the DevTools window vs. a synthetic
//! inspected window. We assert ZERO overlay paints attributed to the
//! DevTools-window ctx and NON-ZERO for the inspected-window ctx.
//!
//! This FAILS if the §15.7 gate is collapsed (e.g. a shared
//! "current window" cell that paints the overlay into BOTH windows, or
//! attributes the inspected click to the DevTools window) — that is
//! exactly the cross-window cross-pollination failure class the card
//! targets.

use openapp_devtools::{install_devtools_with, open_devtools_window, DevToolsConfig};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_platform::headless::DEFAULT_SIZE;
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

// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=invariant-witness; mechanism=paint_devtools_overlays gates on ctx.window_id (§15.7 overlays.rs:785-789) so overlay paint is attributed to the INSPECTED window ONLY, never the DevTools window — the cross-window isolation discriminator (ARCH §12.6/§15.7). A shared "current window" that cross-pollinates provenance would paint the overlay into BOTH windows and FAIL this test.
#[test]
fn click_in_window_a_is_attributed_to_window_a_only() {
    let _dispatcher_guard =
        openapp_platform::window::install_production_dispatcher_for_test_support();
    openapp_platform::window::take_open_window_request_count_for_test_support();

    let body = || openapp_widget::WidgetApp::root(openapp_widgets::text("hello"));
    let app = openapp_widget::WidgetApp::new(body);
    let _harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    let handle = install_devtools_with(DevToolsConfig::default());
    open_devtools_window(handle, openapp_platform::WindowId::MAIN).expect("open");

    // Window A (DevTools) = the registered DevTools window id.
    let devtools_id = openapp_devtools::devtools_opened_window_id()
        .expect("devtools_opened_window_id is Some after open_devtools_window");

    openapp_devtools::set_fps_overlay_enabled(true);
    openapp_devtools::set_hit_test_overlay_enabled(true);

    let theme = theme_for(false);
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));

    // ── Window-id isolation, direction 1: a paint targeting the
    //    DevTools window must NOT cross-pollinate overlay ops into it.
    //    §15.7 gate (overlays.rs:785-789) short-circuits the callback
    //    BEFORE any painter touch / trace emission. ──
    let baseline = count_paint_with_kind("FpsOverlay");
    let mut painter = make_painter();
    for _ in 0..10 {
        let viewport = openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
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
    let devtools_delta = count_paint_with_kind("FpsOverlay") - baseline;

    assert_eq!(
        devtools_delta, 0,
        "[§15.7 cross-window isolation] paint_devtools_overlays MUST emit ZERO \
         overlay paints attributed to the DevTools window \
         (ctx.window_id == devtools_opened_window_id == {devtools_id:?}). \
         Got {devtools_delta} over 10 passes — the §15.7 window-id gate is \
         collapsed: a click/paint is cross-pollinated into the wrong window."
    );

    // ── Window-id isolation, direction 2 (control): a paint targeting
    //    a DIFFERENT (inspected) window IS attributed to it. Confirms
    //    the gate is window-specific, not a blanket suppression. ──
    let inspected_id = openapp_platform::WindowId::from_raw(NonZeroU64::new(99).expect("non-zero"));
    assert_ne!(
        inspected_id, devtools_id,
        "test invariant: synthetic inspected_id must differ from devtools_id"
    );

    let before_inspected = count_paint_with_kind("FpsOverlay");
    let mut painter2 = make_painter();
    for _ in 0..10 {
        let viewport = openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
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
    let inspected_delta = count_paint_with_kind("FpsOverlay") - before_inspected;

    assert!(
        inspected_delta >= 10,
        "[§15.7 cross-window isolation control] paint_devtools_overlays MUST emit \
         ≥10 overlay paints when ctx.window_id is the INSPECTED window \
         ({inspected_id:?}, != DevTools window). Got {inspected_delta} over 10 \
         passes — the gate is over-eager (suppressing ALL windows), which would \
         also mis-attribute provenance."
    );

    openapp_devtools::set_fps_overlay_enabled(false);
    openapp_devtools::set_hit_test_overlay_enabled(false);
}
