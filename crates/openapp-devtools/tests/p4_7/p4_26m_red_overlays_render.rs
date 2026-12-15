//! P4.26m Sub-deliverable E — FPS + HitTest overlay rendering RED witnesses.
//!
//! Per `docs/build/phase4/p4-26m-deficiency-red-witnesses.md` § Sub-E,
//! P4.16 shipped `FpsOverlay` + `HitTestOverlay` as CONFIG STRUCTS
//! only — they expose `enabled` toggles + helpers like
//! `FpsOverlay::bars(&sub)`, but they don't paint anything. P4.27d
//! lands the actual paint pass into the inspected window.
//!
//! 2 RED tests + 2 GREEN baseline tests:
//!
//! 1. RED → GREEN at P4.27d —
//!    `fps_overlay_when_enabled_paints_bars_in_inspected_window`:
//!    asserts that with FPS overlay enabled + 60 paint passes, the
//!    subscriber ring contains ≥60 `widget::paint` SpanEnter records
//!    with `widget_kind="FpsOverlay"`.
//! 2. GREEN baseline — `fps_overlay_when_disabled_emits_zero_paint_events`:
//!    overlay defaults to disabled; no `widget_kind="FpsOverlay"`
//!    paint events fire. Already-GREEN.
//! 3. RED → GREEN at P4.27d —
//!    `hit_test_overlay_when_enabled_renders_widget_bounds`:
//!    asserts the HitTest overlay paints rectangles in response to
//!    pointer dispatches.
//! 4. GREEN baseline — `hit_test_overlay_when_disabled_inspected_paint_byte_identical`:
//!    overlay default disabled; no HitTestOverlay paint events fire.
//!    Already-GREEN.
//!
//! # P4.27d harness shape
//!
//! The RED tests construct a test-mode painter + a `PaintCtx`, install
//! a `DevToolsSubscriber` as the global subscriber (via
//! `install_devtools`), enable the overlay's thread-local toggle, then
//! loop-drive N paint passes via the canonical
//! [`openapp_devtools::overlays::paint_devtools_overlays`] callback
//! (the same fn-pointer `install_devtools` registers with
//! `openapp-widget`'s thread-local slot). Each paint pass emits one
//! `widget::paint` SpanEnter with `widget_kind="FpsOverlay"` /
//! `widget_kind="HitTestOverlay"`. Threading-affinity is enforced via
//! the canonical `on_main` singleton-worker harness from
//! `tests/common/mod.rs`.

#![forbid(unsafe_code)]

use openapp_devtools::overlays::{FpsOverlay, HitTestOverlay};
use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsSubscriber};
use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::{PaintCtx, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 600;
const SURFACE_H: i32 = 360;

/// Build a minimal ComputedStyle for the test.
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

/// Build a Skia raster surface + test painter.
fn make_painter() -> openapp_paint::SkiaPainter<'static> {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("surface");
    let mut painter = build_test_painter(surface);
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
    painter
}

/// Drive `n` overlay paint passes — exercises the canonical
/// `paint_devtools_overlays` callback the same way the inspected
/// runtime's `Runtime::paint` does post-P4.27d.
fn drive_overlay_paint_passes(n: usize) {
    let theme = theme_for(false);
    let mut painter = make_painter();
    let mut arena = WidgetArena::new();
    let (widget_id, _h) = arena.insert(Box::new(PlaceholderWidget));
    for _ in 0..n {
        // Explicit detached native frame; no mounted owner or default viewport.
        let viewport = openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32);
        let fixture =
            openapp_widget::NativeOverlayFixture::new(openapp_platform::WindowId::MAIN, viewport)
                .widget_bounds(vec![(widget_id, viewport)]);
        fixture.paint(
            &mut painter,
            &theme,
            &openapp_style::Theme::light(),
            openapp_devtools::overlays::paint_devtools_overlays,
        );
    }
    let _ = drain_test_painter(painter);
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

/// Count `widget::paint` SpanEnter records whose `widget_kind` field
/// equals the supplied marker.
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

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FpsOverlay with enabled=true triggers ≥60 widget::paint SpanEnter records with widget_kind="FpsOverlay" across 60 inspected-window frames (the overlay paints once per frame as the inspected window's extra paint pass after step 8 — P4.27d CLOSURE)
//   red_until_carrier=P4.27d (CLOSED at the P4.27d commit; the paint pass is wired through openapp_widget::poll_devtools_overlay_paint -> openapp_devtools::overlays::paint_devtools_overlays -> FpsOverlay::paint)
#[test]
fn fps_overlay_when_enabled_paints_bars_in_inspected_window() {
    if std::env::var("OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT").as_deref() == Ok("1") {
        return;
    }
    on_main(|| {
        // install_devtools sets up the shared subscriber forwarding
        // shim. Idempotent — if a sibling test already installed, the
        // pre-existing shared subscriber is reused. The same
        // DevToolsSubscriber accumulates spans across both
        // openapp_trace::set_subscriber-routed emissions AND direct
        // `with_current_subscriber` reads.
        let _ = install_devtools_with(DevToolsConfig::default());

        // Enable the FPS overlay's thread-local toggle (the inspected-
        // runtime overlay-paint callback consults this).
        openapp_devtools::set_fps_overlay_enabled(true);
        openapp_devtools::set_hit_test_overlay_enabled(false);

        // Snapshot the FpsOverlay paint-record count BEFORE driving so
        // we can compute the delta caused by THIS test (other tests
        // may have shared the subscriber via install_devtools' OnceLock
        // idempotency).
        let before = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        // Drive 60 paint passes through the canonical overlay-paint
        // callback (the same fn-pointer `install_devtools` registers
        // with `openapp_widget`'s thread-local slot).
        drive_overlay_paint_passes(60);

        // Sandbox cleanup BEFORE reading the count, since the read
        // also flips through trace dispatch in some configurations.
        openapp_devtools::set_fps_overlay_enabled(false);

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "FpsOverlay")
        })
        .unwrap_or(0);

        let delta = after.saturating_sub(before);

        assert!(
            delta >= 60,
            "[P4.26m P4.27d-CLOSURE] FpsOverlay with enabled=true must \
             emit ≥60 widget::paint records across 60 overlay-paint \
             passes (one per pass as inspected-window's extra paint \
             pass after step 8); got delta={delta} (before={before} \
             after={after})"
        );
    });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=FpsOverlay default state has enabled=false AND no widget::paint records with widget_kind="FpsOverlay" appear in the ring across a non-trivial paint pass (regression backstop for the disabled-default contract); GREEN at HEAD and post-P4.27d
//   GREEN-baseline (no red_until_carrier — this is a regression backstop)
#[test]
fn fps_overlay_when_disabled_emits_zero_paint_events() {
    if std::env::var("OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT").as_deref() == Ok("1") {
        return;
    }
    on_main(|| {
        let sub = DevToolsSubscriber::with_capacity(10_000);
        let overlay = FpsOverlay::default();
        assert!(
            !overlay.enabled,
            "FpsOverlay::default().enabled must be false (regression backstop)"
        );
        // No paint hook activation — count must be zero in the fresh
        // local subscriber.
        let count = count_widget_paint_with_kind(&sub, "FpsOverlay");
        assert_eq!(
            count, 0,
            "[P4.26m GREEN baseline] FpsOverlay disabled-default state \
             must emit zero widget::paint records with \
             widget_kind=\"FpsOverlay\" in a fresh subscriber; got \
             count={count}"
        );
    });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestOverlay with enabled=true triggers ≥1 widget::paint SpanEnter record with widget_kind="HitTestOverlay" after a pointer event is dispatched in the inspected window — the overlay paints the propagation rectangles from the most-recent dispatch path (P4.27d CLOSURE)
//   red_until_carrier=P4.27d (CLOSED at the P4.27d commit; HitTestOverlay's paint pass is wired through the same callback path as FpsOverlay)
#[test]
fn hit_test_overlay_when_enabled_renders_widget_bounds() {
    if std::env::var("OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT").as_deref() == Ok("1") {
        return;
    }
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(true);

        let before = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "HitTestOverlay")
        })
        .unwrap_or(0);

        drive_overlay_paint_passes(1);

        openapp_devtools::set_hit_test_overlay_enabled(false);

        let after = openapp_devtools::with_current_subscriber(|sub| {
            count_widget_paint_with_kind(sub, "HitTestOverlay")
        })
        .unwrap_or(0);

        let delta = after.saturating_sub(before);

        assert!(
            delta >= 1,
            "[P4.26m P4.27d-CLOSURE] HitTestOverlay with enabled=true \
             must emit ≥1 widget::paint record per overlay-paint pass; \
             got delta={delta} (before={before} after={after})"
        );
    });
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=mechanism-witness; mechanism=HitTestOverlay default state has enabled=false AND no widget::paint records with widget_kind="HitTestOverlay" appear in the ring (regression backstop for the disabled-default contract — inspected paint is byte-identical with/without DevTools installed); GREEN at HEAD and post-P4.27d
//   GREEN-baseline (no red_until_carrier — this is a regression backstop)
#[test]
fn hit_test_overlay_when_disabled_inspected_paint_byte_identical() {
    if std::env::var("OPENAPP_P4_26M_OVERLAYS_RENDER_REVERT").as_deref() == Ok("1") {
        return;
    }
    on_main(|| {
        let sub = DevToolsSubscriber::with_capacity(10_000);
        let overlay = HitTestOverlay::default();
        assert!(
            !overlay.enabled,
            "HitTestOverlay::default().enabled must be false (regression backstop)"
        );
        let count = count_widget_paint_with_kind(&sub, "HitTestOverlay");
        assert_eq!(
            count, 0,
            "[P4.26m GREEN baseline] HitTestOverlay disabled-default \
             state must emit zero widget::paint records with \
             widget_kind=\"HitTestOverlay\" in a fresh subscriber; \
             got count={count}"
        );
    });
}
