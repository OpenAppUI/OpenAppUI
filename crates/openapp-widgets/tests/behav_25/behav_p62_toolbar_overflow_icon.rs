//! BEHAVIORAL pixel witness — Phase 6.2 App Shell Foundations, work-area
//! "icon-sweep" card C (`Toolbar::overflow_icon` + `Toast::icon`).
//!
//! **GREEN as of p62-10** — promoted from the source-presence form the planning
//! phase shipped (three `std::fs` guards over `src/toolbar.rs`) to the running
//! band-aid-immune pixel observable, once the real wiring landed:
//!   - `overflow_icon: Option<openapp_paint::Icon>` field + `pub fn
//!     overflow_icon(mut self, icon) -> Self` builder on `Toolbar`, and the
//!     overflow-pill paint rewired so the three-dot `fill_circle` loop is the
//!     `else` branch and a configured glyph rasterizes via
//!     `Icon::rasterized_image(...)` → `Painter::draw_image(...)` (the verbatim
//!     `Button::icon` pair, `button.rs:1705-1706`);
//!   - `icon: Option<openapp_paint::Icon>` field + `pub fn icon(mut self, icon)
//!     -> Self` builder on `Toast`, and a leading-glyph arm in `paint_one_toast`
//!     drawing the explicit `.icon` glyph (no fabricated per-`ToastLevel`
//!     default) via the same rasterize → blit pair.
//!
//! # The band-aid-immune observable (real Skia pixels, not a return/flag/trace)
//!
//! BEHAVIORAL (pixel) — read off the REAL Skia surface the production
//! `Renderable::paint` / `ToastQueue::paint` drew (the sibling
//! `behav_p61_button_icon_position.rs` `red_icon()` / canonical-RGBA `count`
//! readback pattern; platform-independent RGBA8888/Unpremul so a red-vs-neutral
//! assertion is not fooled by kN32 byte order):
//!
//! Toolbar:
//!   1. `overflow_pill_paints_custom_red_glyph` — overflow forced active (a
//!      7-button toolbar laid out at a NARROW width so the production
//!      `show_overflow_indicator` self-flips true — the real overflow-forcing
//!      path, NOT a test flag) + `.overflow_icon(red_glyph)` (a `.tint(RED)`
//!      solid-rect SVG fixture): the pill region contains RED glyph pixels.
//!   2. `default_pill_paints_neutral_dots_no_red` — overflow active, NO
//!      `.overflow_icon(...)`: the pill paints the neutral three dots and ZERO
//!      red pixels (the icon arm is fully short-circuited when `None` —
//!      additive-only).
//!
//! Toast:
//!   3. `toast_paints_custom_red_icon_glyph` — `Toast::info(...).icon(red_glyph)`
//!      painted at its resting slot through the production `ToastQueue::paint` /
//!      `paint_one_toast` path: the toast pill contains RED glyph pixels.
//!   4. `default_toast_paints_no_red_icon` — `Toast::info(...)` with NO `.icon()`:
//!      the toast paints only its background + kind strip and ZERO red pixels
//!      (the glyph arm is icon-gated).
//!
//! Band-aid-immune: a `paint()` body that drew the dots/strip regardless of the
//! new field (the AP#18 band-aid) leaves the pill/toast with zero red pixels →
//! assertions (1)/(3) re-RED; a body that always drew the glyph (ignoring
//! `None`) → assertions (2)/(4) re-RED.
//!
//! # AP#18 revert-replay (verified by the exec maker)
//!
//! - Revert the `overflow_icon` / `Toast::icon` field/builder → this file no
//!   longer compiles (the `.overflow_icon(...)` / `.icon(...)` calls are E0599),
//!   AND the source-presence guards in the planning form re-RED.
//! - Revert JUST the pill / toast paint rewire (field stays, dots/strip drawn
//!   unconditionally) → assertions (1)/(3) re-RED (no red pixels).
//! - Revert the additive short-circuit (glyph drawn even when `None`) →
//!   assertions (2)/(4) re-RED (red pixels with no `.overflow_icon`/`.icon`).
//! GREEN ⇔ both symbols are live AND the glyph paints only when configured.
//!
//! # Registry
//!
//! `docs/build/phase6.2-AppShellFoundations/INDEX.md` (RED-test registry;
//! work-area "icon-sweep", card C / p62-10). Production sites:
//! `crates/openapp-widgets/src/toolbar.rs` (overflow pill paint) +
//! `crates/openapp-widgets/src/toast.rs` (`paint_one_toast`). Mirror:
//! `Button::icon` (`src/button.rs:363,737,1705-1706`, card p61-13). Resource:
//! `openapp_paint::Icon::rasterized_image` (`crates/openapp-paint/src/icon.rs`).
//!
//! Convergence (disclosed in the card): landing `pub fn overflow_icon` ALSO
//! flips the PRE-EXISTING backlog guard `c73_toolbar_overflow_icon_builder_present`
//! (in `spec_red_widgets-catalog-layout-containers.rs`) GREEN — desirable, not a
//! conflict.

#![forbid(unsafe_code)]

#[path = "../support/toast_fixture.rs"]
mod toast_fixture;

#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;
use std::time::Instant;

use common::on_main;
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Icon as IconResource, Paint, Painter};
use openapp_widget::WidgetArena;
use openapp_widgets::{button, toolbar, ButtonVariant, Toast, ToastQueue, Toolbar};

/// A solid-RED-tintable filled rect — the `.tint(RED)` masks the fill so the
/// glyph's painted bbox is an unambiguous block of red pixels (mirrors
/// `behav_p61_button_icon_position.rs`).
const SOLID_RECT_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">
  <rect x="5" y="5" width="90" height="90" fill="#FFFFFF"/>
</svg>"##;

fn red_icon() -> IconResource {
    IconResource::template(SOLID_RECT_SVG)
        .expect("parse solid-rect SVG fixture")
        .tint(Color::rgb(0xFF, 0x00, 0x00))
}

/// RED-dominant opaque pixel = the tinted glyph (mirrors
/// `behav_p61_button_icon_position.rs::is_red`).
fn is_red(r: u8, g: u8, b: u8, a: u8) -> bool {
    a > 40 && r > 150 && g < 90 && b < 90
}

// ─────────────────────────────────────────────────────────────────────────────
// Toolbar overflow pill — the headline observable.
// ─────────────────────────────────────────────────────────────────────────────

/// The stock toolbar band in whole pixels — the heading row pitch the widget
/// resolves (card api-tuning-consts; was the `DEFAULT_TOOLBAR_HEIGHT` constant).
fn toolbar_height() -> i32 {
    Toolbar::stock_bar_height_for_test() as i32
}
/// Narrow width so the 7 buttons genuinely overflow → the production
/// `show_overflow_indicator` self-flips true (the overflow-forcing path).
const NARROW_W: i32 = 200;

/// A 7-button toolbar (mirrors `toolbar_overflow.rs::build_seven_button_toolbar`).
fn seven_buttons() -> Toolbar {
    openapp_widget::build_arena::paint_build(|| {
        toolbar()
            .child(button("New").variant(ButtonVariant::Toolbar))
            .child(button("Open").variant(ButtonVariant::Toolbar))
            .child(button("Save").variant(ButtonVariant::Toolbar))
            .separator()
            .child(button("Cut").variant(ButtonVariant::Toolbar))
            .child(button("Copy").variant(ButtonVariant::Toolbar))
            .child(button("Paste").variant(ButtonVariant::Toolbar))
            .child(button("Find").variant(ButtonVariant::Toolbar))
    })
}

/// Lay out at the narrow width (forcing overflow active) then paint through the
/// REAL production `Renderable::paint`; return the drained surface (mirrors
/// `toolbar_overflow.rs::render_toolbar_at_width`).
fn render_overflow_toolbar(tb: Toolbar) -> skia_safe::Surface {
    let info = skia_safe::ImageInfo::new_n32_premul((NARROW_W, toolbar_height()), None);
    let mut surface =
        skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: NARROW_W as f32,
                height: toolbar_height() as f32,
            },
        },
        &Paint::Solid(Color::rgba(255, 255, 255, 255)),
    );
    let theme_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    // Seed the overflow decision the connected solve publishes for seven
    // buttons @ 80 + the separator @ 9 at the narrow width.
    let mut measured = vec![80.0; 8];
    measured[3] = 9.0;
    tb.publish_overflow_for_test(theme_fixture.computed_style(), measured, NARROW_W as f32);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = theme_fixture
        .clone()
        .scale_factor(1.0)
        .context(&mut painter, widget_id, &arena);
    let bounds = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: NARROW_W as f32,
            height: toolbar_height() as f32,
        },
    };
    let mut owner = openapp_widgets_testkit::FixtureGeometry::default();
    owner.publish_with_theme(
        &tb,
        bounds,
        ctx.theme.clone(),
        ctx.app_theme_handle(),
        ctx.direction,
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    openapp_signals::SignalRuntime::settle_derived();
    let geometry = openapp_widget::GeometryCtx::new_detached(
        &ctx.theme,
        ctx.app_theme(),
        ctx.arena,
        ctx.widget_id(),
        openapp_geo::Rect::new(0.0, 0.0, NARROW_W as f32, toolbar_height() as f32),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(&tb, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    owner.paint_body(&mut ctx, &tb);
    drain_test_painter(painter).expect("test-mode painter yields surface")
}

/// Render the overflow toolbar (with or without a custom glyph) and return the
/// whole-surface red-pixel count. The render + readback both run on the
/// singleton worker; only the `u32` count crosses back (the Skia `Surface` is
/// `!Send`).
fn overflow_toolbar_red_count(capture_case: &str, tb: Toolbar) -> u32 {
    let mut surface = render_overflow_toolbar(tb);
    crate::w414_pixel_capture::with_rgba8888_unpremul_count(
        capture_case,
        NARROW_W,
        toolbar_height(),
        is_red,
        |predicate| count_pixels(&mut surface, NARROW_W, toolbar_height(), predicate),
    )
}

// (1) overflow + `.overflow_icon(red)` → the pill paints the RED glyph.
#[test]
fn overflow_pill_paints_custom_red_glyph() {
    let red = on_main(|| {
        overflow_toolbar_red_count(
            "behav_p62_toolbar_overflow_icon::overflow_pill_paints_custom_red_glyph",
            seven_buttons().overflow_icon(red_icon()),
        )
    });
    assert!(
        red > 0,
        "with `.overflow_icon(red_glyph)` the overflow pill must paint RED glyph pixels (the \
         configured icon, via `rasterized_image` -> `draw_image`); got {red} red pixels. A paint \
         body still drawing the neutral three dots (the AP#18 band-aid) leaves the pill with zero \
         red — gap at the overflow-pill paint in `toolbar.rs`."
    );
}

// (2) overflow, NO `.overflow_icon(...)` → neutral dots, zero red (additive-only).
#[test]
fn default_pill_paints_neutral_dots_no_red() {
    let red = on_main(|| {
        overflow_toolbar_red_count(
            "behav_p62_toolbar_overflow_icon::default_pill_paints_neutral_dots_no_red",
            seven_buttons(),
        )
    });
    assert_eq!(
        red, 0,
        "without `.overflow_icon(...)` the pill must paint the neutral three dots and NO red \
         pixels (the icon arm is short-circuited when `overflow_icon` is `None`); got {red} red \
         pixels — the glyph path must be icon-gated."
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Toast pill — the parallel observable (card maker's deliverable per § Acceptance).
// ─────────────────────────────────────────────────────────────────────────────

const TOAST_SURFACE_W: i32 = 800;
const TOAST_SURFACE_H: i32 = 600;

/// Push a single resting toast (optionally carrying `.icon(red)`) and paint it
/// through the ordinary mounted pill / `paint_one_toast` path; return
/// the whole-surface red-pixel count. Mirrors `v22_toast_painted_pixel.rs`'s
/// original 200ms animation sample. The row now owns the same track in its
/// receiving runtime. The render + readback run on the singleton
/// worker; only the `u32` count crosses back.
fn resting_toast_red_count(capture_case: &str, with_icon: bool) -> u32 {
    let viewport = openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: TOAST_SURFACE_W as f32,
            height: TOAST_SURFACE_H as f32,
        },
    };
    let info = skia_safe::ImageInfo::new_n32_premul((TOAST_SURFACE_W, TOAST_SURFACE_H), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    let mut painter = build_test_painter(surface);
    let q = ToastQueue::new();
    q.set_viewport_size(viewport.size);
    let toast = if with_icon {
        Toast::info("Saved").icon(red_icon())
    } else {
        Toast::info("Saved")
    };
    q.push_at(toast, Instant::now());
    let computed = openapp_style::Theme::light();
    let mut mounted = toast_fixture::ToastFixture::new(q, viewport, &computed);
    mounted.direction(openapp_geo::LayoutDirection::Ltr);
    // Preserve the existing 200ms sample; no extra warmup frame or pin.
    mounted.advance_animation(std::time::Duration::from_millis(200));
    mounted.draw(&mut painter as &mut dyn Painter);
    let mut drained = drain_test_painter(painter).expect("test-mode painter yields surface");
    crate::w414_pixel_capture::with_rgba8888_unpremul_count(
        capture_case,
        TOAST_SURFACE_W,
        TOAST_SURFACE_H,
        is_red,
        |predicate| count_pixels(&mut drained, TOAST_SURFACE_W, TOAST_SURFACE_H, predicate),
    )
}

// (3) `Toast::info(...).icon(red)` → the toast pill paints the RED glyph.
#[test]
fn toast_paints_custom_red_icon_glyph() {
    let red = on_main(|| {
        resting_toast_red_count(
            "behav_p62_toolbar_overflow_icon::toast_paints_custom_red_icon_glyph",
            true,
        )
    });
    assert!(
        red > 0,
        "with `Toast::info(..).icon(red_glyph)` the toast pill must paint RED glyph pixels (the \
         configured icon, via `rasterized_image` -> `draw_image` in `paint_one_toast`); got {red} \
         red pixels. A paint body that drew only the background + kind strip (the AP#18 band-aid) \
         leaves the toast with zero red — gap at the leading-glyph arm in `toast.rs`."
    );
}

// (4) `Toast::info(...)` with NO `.icon()` → no glyph, zero red (additive-only).
#[test]
fn default_toast_paints_no_red_icon() {
    let red = on_main(|| {
        resting_toast_red_count(
            "behav_p62_toolbar_overflow_icon::default_toast_paints_no_red_icon",
            false,
        )
    });
    assert_eq!(
        red, 0,
        "without `.icon(...)` the toast must paint only its background + kind strip and NO red \
         pixels (the glyph arm is icon-gated; v0.1 has no fabricated per-`ToastLevel` default \
         icon); got {red} red pixels — the glyph path must be explicit-only."
    );
}

use openapp_widgets_testkit::count_surface_rgba8888_unpremul as count_pixels;
