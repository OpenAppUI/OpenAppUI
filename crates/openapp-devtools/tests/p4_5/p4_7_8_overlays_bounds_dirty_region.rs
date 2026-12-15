//! P4.7.8 — AP#15 RED pixel-witnesses for the two guarded §15.7 overlays:
//! widget-bounds (colored rectangles) + dirty-region/`DamageSet`.
//!
//! # What these witnesses pin (the documented spec-gap)
//!
//! ARCH §15.7 (`docs/ARCHITECTURE.md` L6095-L6104) documents four
//! toggleable debug overlays painted into the **inspected** window via a
//! separate post-step-8 paint pass. At HEAD (`681f177`)
//! `crates/openapp-devtools/src/inner/overlays.rs` defines ONLY
//! `FpsOverlay` + `HitTestOverlay`. The two guarded §15.7 overlays —
//!   - "Widget bounds as colored rectangles."          (L6099)
//!   - "Dirty-region rectangles (this frame's DamageSet…)" (L6101)
//!     — are ABSENT, and so are their enable toggles. The source-presence
//!     guards `overlays_module_paints_widget_bounds_overlay` /
//!     `overlays_module_paints_dirty_region_damage_set_overlay`
//!     (`spec_red_arch_s15_devtools_window_views_3.rs:86,120`) are the
//!     conformance FLOOR; these witnesses are the binding PIXEL proof that
//!     the overlays actually PAINT into the inspected viewport (closing the
//!     green-but-broken gap a source-presence-only type would leave).
//!
//! # Why RED at HEAD (for THIS card's gap, not an unrelated failure)
//!
//! Each witness flips `openapp_widget::set_layout_bounds_overlay_enabled` (the one
//! bounds overlay, also toggled by accelerator+Shift+B and the Bounds chip) /
//! `set_dirty_region_overlay_enabled`. Neither symbol exists at HEAD, so
//! these test bodies FAIL TO COMPILE against the HEAD crate — the exact
//! documented gap (the §15.7 bounds + dirty-region overlays, with their
//! enable toggles, are not built). When Steps 1-4 of the card land
//! (toggle pairs + `BoundsOverlay` / `DirtyRegionOverlay` types + their
//! paint impls + the dispatch extension), these compile AND the pixel
//! assertions pass: the overlays stroke rectangles into the inspected
//! surface.
//!
//! # Pixel-witness shape (NOT span-fired, NOT signal-flipped)
//!
//! Every witness drives a production-shape overlay paint into the
//! INSPECTED window's `NativeOverlayCtx` — the established V-23 overlay
//! ship-gate shape (`v23_p4_27d_hit_test_overlay_paint.rs`): allocate
//! widget identities, declare their native rectangles and viewport in
//! `NativeOverlayFixture`, and call the public
//! `openapp_devtools::overlays::paint_devtools_overlays(&mut ctx)`, then
//! READ BACK THE SURFACE PIXELS and assert the overlay painted (the
//! enabled surface has non-backdrop overlay pixels the disabled surface
//! does not). The assertion is on RENDERED PIXELS reached through a
//! driven paint pass — never on "the span fired" or "the flag flipped".
//! No witness uses `open_secondary_window`.

#![forbid(unsafe_code)]

use openapp_geo::space::{Point, Rect};
use openapp_geo::Size;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, WidgetArena};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE_W: i32 = 600;
const SURFACE_H: i32 = 360;

/// Mid-gray backdrop the test fills before driving the overlay paint, so
/// any overlay stroke is a non-backdrop pixel. Matches the V-23 shape
/// (`Color::rgba(0x80, 0x80, 0x80, 0xFF)`). `Color` is a `u32` newtype,
/// so the read-back RGBA bytes are compared against these channel
/// literals directly (see [`count_non_backdrop_pixels`]).
const BACKDROP_R: u8 = 0x80;
const BACKDROP_G: u8 = 0x80;
const BACKDROP_B: u8 = 0x80;
const BACKDROP: Color = Color::rgba(BACKDROP_R, BACKDROP_G, BACKDROP_B, 0xFF);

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

/// Read the raster surface back into canonical RGBA8 and count the
/// pixels that differ from the backdrop fill. Mirrors the golden
/// harness's `surface_to_rgba` (`openapp-paint` test_support/golden.rs)
/// — `Surface::read_pixels` with an explicit RGBA8888 destination so the
/// byte layout is platform-independent.
fn count_non_backdrop_pixels(surface: &mut skia_safe::Surface) -> usize {
    let w = surface.width();
    let h = surface.height();
    let row_bytes = (w as usize) * 4;
    let mut rgba = vec![0u8; (h as usize) * row_bytes];
    let info = skia_safe::ImageInfo::new(
        (w, h),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    assert!(
        surface.read_pixels(&info, &mut rgba, row_bytes, (0, 0)),
        "read_pixels failed — cannot witness rendered overlay pixels"
    );
    rgba.chunks_exact(4)
        .filter(|px| px[0] != BACKDROP_R || px[1] != BACKDROP_G || px[2] != BACKDROP_B)
        .count()
}

/// Emit, for each target widget, BOTH a `widget::paint` and a
/// `widget::handle` SpanEnter carrying the §15.3 contract key `widget`
/// (the field the overlay's `resolve_span_to_widget_id` reads, regardless
/// of span name — overlays.rs:537,545). The card says the bounds overlay
/// walks "`widget::paint` (or `widget::handle`)" spans; emitting both
/// names keeps this witness green under whichever name the impl chooses
/// while staying RED at HEAD on the missing toggle. Mirrors the V-23
/// hit-test fixture's `populate_synthetic_pointer_dispatch` field shape.
fn emit_widget_spans(target_widget_ids: &[u64]) {
    let mut t = 1_000_000_000u64;
    for wid in target_widget_ids {
        for name in ["widget::paint", "widget::handle"] {
            let id = openapp_trace::__alloc_span_id();
            let fields: [openapp_trace::Field<'_>; 1] =
                [("widget", openapp_trace::FieldValue::U64(*wid))];
            openapp_trace::__dispatch(openapp_trace::Trace::SpanEnter {
                id,
                parent: None,
                name,
                fields: &fields,
                wall_time_ns: t,
            });
            t += 1_000;
        }
    }
}

/// Emit a per-frame `paint::damage_rect` Event into the ring (the event
/// the runtime emits at `runtime.rs:5191`), so the dirty-region overlay's
/// optional `rect_count` label has data. The bounding `damage_rect` the
/// overlay strokes comes from `ctx.damage_rect`, not this event — this is
/// the enrichment cross-check the card describes (§3 Step 3).
fn emit_damage_rect_event(rect_count: u64, full_repaint: bool, w: f64, h: f64) {
    let fields: [openapp_trace::Field<'_>; 4] = [
        ("rect_count", openapp_trace::FieldValue::U64(rect_count)),
        (
            "full_repaint",
            openapp_trace::FieldValue::Bool(full_repaint),
        ),
        ("w", openapp_trace::FieldValue::F64(w)),
        ("h", openapp_trace::FieldValue::F64(h)),
    ];
    openapp_trace::__dispatch(openapp_trace::Trace::Event {
        name: "paint::damage_rect",
        parent: None,
        fields: &fields,
        wall_time_ns: 1_000_020_000,
    });
}

/// Build a painter over a fresh raster surface pre-filled with the
/// backdrop. The painter owns the surface until `drain_test_painter`
/// recovers it for pixel read-back. Mirrors the V-23 `paint_to_surface`
/// setup.
fn backdrop_painter() -> openapp_paint::SkiaPainter<'static> {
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
        &Paint::Solid(BACKDROP),
    );
    painter
}

/// Build the populated arena + bounds sidecar shared by the bounds
/// witness. ≥2 widgets at distinct, non-overlapping interior rects.
type NativeTestBounds = Vec<(openapp_geo::WidgetId, Rect<openapp_geo::space::Window>)>;

fn arena_with_two_widgets() -> (
    WidgetArena,
    NativeTestBounds,
    openapp_geo::WidgetId,
    u64,
    u64,
) {
    let mut arena = WidgetArena::new();
    let (root_id, _h) = arena.insert(Box::new(PlaceholderWidget));
    let (child1_id, _h) = arena.insert(Box::new(PlaceholderWidget));
    let (child2_id, _h) = arena.insert(Box::new(PlaceholderWidget));

    // These literal rectangles declare this detached fixture's native frame.
    let bounds: Vec<(openapp_geo::WidgetId, Rect<openapp_geo::space::Window>)> = vec![
        (
            root_id,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
        ),
        (
            child1_id,
            Rect {
                origin: Point::new(60.0, 60.0),
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
        ),
        (
            child2_id,
            Rect {
                origin: Point::new(320.0, 180.0),
                size: Size {
                    width: 200.0,
                    height: 120.0,
                },
            },
        ),
    ];
    let c1 = child1_id.raw().get();
    let c2 = child2_id.raw().get();
    (arena, bounds, root_id, c1, c2)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=paint-pixel-witness; mechanism=the layout-bounds overlay strokes a colored rectangle at every laid-out widget's bounds in the inspected viewport when set_layout_bounds_overlay_enabled(true); zero painter mutation when disabled (BC #4); §15.7 BINDING via inspected-window PaintCtx
//
// AP#15 RED (this card's gap): RED at HEAD because
// `openapp_devtools::set_bounds_overlay_enabled` does not exist
// (overlays.rs defines no BoundsOverlay + no enable toggle) — the call
// site does not compile. GREEN when the §15.7 widget-bounds overlay +
// its toggle land. Rendered fact: the overlay paints colored stroke
// rectangles at each widget's bounds — asserted on the surface's pixels,
// not on a span/flag.
#[test]
fn witness_bounds_overlay_paints_widget_rectangles() {
    on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let theme = theme_for(false);

        // ── disabled: toggle OFF → backdrop-only (BC #4 zero-drift) ──
        // The fixture supplies all native widget rectangles and a separate
        // explicit full-surface viewport to the canonical overlay callback.
        let (_arena, bounds, root_id, c1, c2) = arena_with_two_widgets();
        emit_widget_spans(&[c1, c2]);

        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(false);
        openapp_widget::set_layout_bounds_overlay_enabled(false);

        let mut painter = backdrop_painter();
        {
            // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                bounds
                    .iter()
                    .find(|(id, _)| *id == root_id)
                    .expect("native fixture root")
                    .1,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
            .damage_rect(None);
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let mut disabled_surface = drain_test_painter(painter).expect("surface");
        let disabled_non_backdrop = count_non_backdrop_pixels(&mut disabled_surface);
        assert_eq!(
            disabled_non_backdrop, 0,
            "BC #4 zero-pixel-drift: with set_layout_bounds_overlay_enabled(false) the \
             bounds overlay must paint NOTHING — the surface should be pure backdrop, \
             but {disabled_non_backdrop} non-backdrop pixels were painted."
        );

        // ── enabled: toggle ON → stroke rectangles at widget bounds ──
        openapp_widget::set_layout_bounds_overlay_enabled(true);
        let mut painter2 = backdrop_painter();
        {
            // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                bounds
                    .iter()
                    .find(|(id, _)| *id == root_id)
                    .expect("native fixture root")
                    .1,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
            .damage_rect(None);
            fixture.paint(
                &mut painter2,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        openapp_widget::set_layout_bounds_overlay_enabled(false);
        let mut enabled_surface = drain_test_painter(painter2).expect("surface");
        let enabled_non_backdrop = count_non_backdrop_pixels(&mut enabled_surface);

        // Rendered fact: the widget-bounds overlay strokes rectangles at
        // each widget's bounds — the enabled surface has overlay pixels
        // the backdrop-only disabled surface does not. Threshold is a
        // conservative floor (two stroked rects of width ≥1 over their
        // perimeters paint hundreds of pixels); the point is non-zero,
        // overlay-attributable divergence, asserted on read-back pixels.
        assert!(
            enabled_non_backdrop > 100,
            "§15.7 widget-bounds overlay must stroke colored rectangles at each \
             laid-out widget's bounds in the inspected viewport when enabled — \
             expected the enabled surface to show overlay stroke pixels (>100), \
             got {enabled_non_backdrop}. (Rendered-pixel witness, not span-fired.)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L4; kind=paint-pixel-witness; mechanism=DirtyRegionOverlay::paint strokes a rectangle at this frame's DamageSet bounding box (ctx.damage_rect) in the inspected viewport when set_dirty_region_overlay_enabled(true); nothing when disabled (BC #4) or when ctx.damage_rect is None
//
// AP#15 RED (this card's gap): RED at HEAD because
// `openapp_devtools::set_dirty_region_overlay_enabled` does not exist
// and overlays.rs references no DamageSet / DirtyRegionOverlay — the
// call site does not compile. GREEN when the §15.7 dirty-region overlay
// + its toggle land. Rendered fact: this frame's dirty-region rectangle
// is painted into the inspected viewport — asserted on surface pixels.
#[test]
fn witness_dirty_region_overlay_paints_damage_rectangle() {
    on_main(|| {
        let _ =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        let theme = theme_for(false);

        let mut arena = WidgetArena::new();
        let (root_id, _h) = arena.insert(Box::new(PlaceholderWidget));
        // These literal rectangles declare this detached fixture's native frame.
        let bounds: Vec<(openapp_geo::WidgetId, Rect<openapp_geo::space::Window>)> = vec![(
            root_id,
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: SURFACE_W as f32,
                    height: SURFACE_H as f32,
                },
            },
        )];

        // This frame's DamageSet bounding box — the rect the overlay
        // strokes. Reaches the overlay via ctx.damage_rect (the runtime's
        // `new_with_damage` shape).
        let dirty = Rect {
            origin: Point::new(100.0, 80.0),
            size: Size {
                width: 300.0,
                height: 160.0,
            },
        };

        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(false);

        // ── disabled ──
        openapp_devtools::set_dirty_region_overlay_enabled(false);
        emit_damage_rect_event(3, false, dirty.size.width as f64, dirty.size.height as f64);
        let mut painter = backdrop_painter();
        {
            // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                bounds
                    .iter()
                    .find(|(id, _)| *id == root_id)
                    .expect("native fixture root")
                    .1,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
            .damage_rect(Some(dirty));
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        let mut disabled_surface = drain_test_painter(painter).expect("surface");
        assert_eq!(
            count_non_backdrop_pixels(&mut disabled_surface),
            0,
            "BC #4 zero-pixel-drift: with set_dirty_region_overlay_enabled(false) the \
             dirty-region overlay must paint NOTHING even when ctx.damage_rect is Some."
        );

        // ── enabled ──
        openapp_devtools::set_dirty_region_overlay_enabled(true);
        emit_damage_rect_event(3, false, dirty.size.width as f64, dirty.size.height as f64);
        let mut painter2 = backdrop_painter();
        {
            // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
            let fixture = openapp_widget::NativeOverlayFixture::new(
                openapp_platform::WindowId::MAIN,
                bounds
                    .iter()
                    .find(|(id, _)| *id == root_id)
                    .expect("native fixture root")
                    .1,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
            .damage_rect(Some(dirty));
            fixture.paint(
                &mut painter2,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        openapp_devtools::set_dirty_region_overlay_enabled(false);
        let mut enabled_surface = drain_test_painter(painter2).expect("surface");
        let enabled_non_backdrop = count_non_backdrop_pixels(&mut enabled_surface);

        assert!(
            enabled_non_backdrop > 100,
            "§15.7 dirty-region overlay must stroke a rectangle at this frame's \
             DamageSet bounding box (ctx.damage_rect) in the inspected viewport \
             when enabled — expected overlay stroke pixels (>100), got \
             {enabled_non_backdrop}. (Rendered-pixel witness, not event-fired.)"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=paint-pixel-witness; mechanism=both new overlays inherit the §15.7 BINDING gate — with ctx.window_id == devtools_opened_window_id() the bounds + dirty-region overlays paint ZERO pixels into the DevTools window (inspected-window-only), the a813f181-class blind-spot guard extended to the new overlays
//
// AP#15 RED (this card's gap): RED at HEAD because the new toggles
// `set_bounds_overlay_enabled` / `set_dirty_region_overlay_enabled` do
// not exist — the call sites do not compile. GREEN when the overlays
// land AND correctly ride the existing window-id gate. Rendered fact:
// the DevTools-window paint is backdrop-only even with both new toggles
// on — asserted on surface pixels.
#[test]
fn witness_new_overlays_skip_devtools_window() {
    on_main(|| {
        // Same window-registry setup the §15.7-gate seam test uses
        // (`seam_overlays_skip_devtools_window.rs`): a production
        // dispatcher + a main window so `open_devtools_window` succeeds
        // and `devtools_opened_window_id()` is Some.
        let _dispatcher_guard =
            openapp_platform::window::install_production_dispatcher_for_test_support();
        openapp_platform::window::take_open_window_request_count_for_test_support();
        let app =
            openapp_widget::WidgetApp::new(|| openapp_widget::WidgetApp::root(PlaceholderWidget));
        let _harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = openapp_platform::headless::DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        let handle =
            openapp_devtools::install_devtools_with(openapp_devtools::DevToolsConfig::default());
        // Open the DevTools window so devtools_opened_window_id() is Some.
        openapp_devtools::open_devtools_window(handle, _harness.window_id()).expect("open");
        let devtools_id = openapp_devtools::devtools_opened_window_id()
            .expect("devtools_opened_window_id Some after open");

        let theme = theme_for(false);
        let (_arena, bounds, root_id, c1, c2) = arena_with_two_widgets();
        emit_widget_spans(&[c1, c2]);
        emit_damage_rect_event(2, false, 300.0, 160.0);

        openapp_devtools::set_fps_overlay_enabled(false);
        openapp_devtools::set_hit_test_overlay_enabled(false);
        openapp_widget::set_layout_bounds_overlay_enabled(true);
        openapp_devtools::set_dirty_region_overlay_enabled(true);

        let dirty = Rect {
            origin: Point::new(100.0, 80.0),
            size: Size {
                width: 300.0,
                height: 160.0,
            },
        };
        let mut painter = backdrop_painter();
        {
            // Explicit native identity fixture; the app-theme seed matches old PaintCtx::new.
            let fixture = openapp_widget::NativeOverlayFixture::new(
                devtools_id,
                bounds
                    .iter()
                    .find(|(id, _)| *id == root_id)
                    .expect("native fixture root")
                    .1,
            )
            .widget_bounds(bounds.iter().map(|(id, rect)| (*id, *rect)).collect())
            .damage_rect(Some(dirty));
            fixture.paint(
                &mut painter,
                &theme,
                &openapp_style::Theme::light(),
                openapp_devtools::overlays::paint_devtools_overlays,
            );
        }
        openapp_widget::set_layout_bounds_overlay_enabled(false);
        openapp_devtools::set_dirty_region_overlay_enabled(false);
        let mut surface = drain_test_painter(painter).expect("surface");
        let non_backdrop = count_non_backdrop_pixels(&mut surface);

        assert_eq!(
            non_backdrop, 0,
            "§15.7 BINDING: with ctx.window_id == devtools_opened_window_id the new \
             bounds + dirty-region overlays must paint ZERO pixels (overlays paint \
             into the INSPECTED window ONLY) — got {non_backdrop} overlay pixels in \
             the DevTools-window paint. (Rendered-pixel witness; a813f181-class gate.)"
        );
    });
}
