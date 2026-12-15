//! **CARD B6 — the PARTS axis, witnessed on the Slider (SURFACE kind).**
//!
//! The slider is the clean SURFACE-only part-shaped widget: three filled-box
//! parts (`track` / `track_fill` / `thumb`), each styled by a narrow surface
//! kind (api-h3: a [`FillStyle`](openapp_widget::FillStyle) for the two strips,
//! a [`DiscStyle`](openapp_widget::DiscStyle) for the thumb) via
//! [`Slider::track_style`] / [`Slider::track_fill_style`] /
//! [`Slider::thumb_style`]. These witnesses pin the PARTS-axis INVARIANTS
//! (relationships + resolution-order contract), NOT absolute RGB:
//!
//! 1. **part isolation** — a `thumb_style` override moves the thumb pixel and
//!    leaves BOTH track pixels put; a `track_style` override moves the unfilled
//!    track pixel alone; a `track_fill_style` override moves the filled pixel
//!    alone. (Each fails the plausible wrong fix "the override bleeds into a
//!    sibling part" — e.g. resolving one shared paint for the whole widget.)
//! 2. **identity** — an all-unset part override on every part yields a frame
//!    byte-identical to no override at all (the token default is the base).
//! 3. **reactive** — a `Signal<Paint>` bound as the thumb background flows into
//!    the next paint's resolved fill (the resolve is a live `get()`, not a
//!    construction-time snapshot).
//!
//! The harness mirrors the proven `p4_9_2_controls_pseudo_state_pixel_matrix`
//! main-thread render pattern (build + paint + read_pixels on a singleton
//! worker; only the `Vec<u8>` RGBA buffer crosses the channel).
//!
//! # AP#18 revert-replay (load-bearing proof)
//!
//! Reverting the B6 slider paint wiring (the `resolve_background` reads +
//! `paint_surface_box`) so paint ignores the part overrides collapses the
//! isolation + reactive witnesses to RED: the overridden frame equals the base
//! frame. Confirmed both directions by the maker.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{DiscStyle, FillStyle, PaintCtx, Renderable, WidgetArena};
use openapp_widgets::Slider;
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Surface + render harness ─────────────────────────────────────────

const SURFACE_W: i32 = 220;
const SURFACE_H: i32 = 40;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

// The three probe pixels, derived from the slider's own geometry at value 0.5:
// TRACK_PAD = 8, track_len = 220 - 16 = 204, thumb x = 8 + 0.5*204 = 110, the
// track cross-center is y = 20. The filled strip spans x∈[8,110], the unfilled
// strip x∈[110,212]; the knob disk is centered on (110,20).
const THUMB_PX: (i32, i32) = (110, 20);
const FILL_PX: (i32, i32) = (40, 20);
const TRACK_PX: (i32, i32) = (180, 20);

type Rgba = (u8, u8, u8, u8);

/// Build a slider (via `build`) bound to a `value = 0.5` signal, paint it into a
/// cleared light-theme surface on the worker thread, and return the full RGBA
/// buffer. `build` runs inside the same `SignalScope` as paint so a bound signal
/// it captures is live for the paint's subscribing reads.
fn render_slider<F>(build: F) -> Vec<u8>
where
    F: FnOnce() -> Slider + Send + 'static,
{
    on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let theme = Theme::light();
            let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
            let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
            let mut painter = build_test_painter(surface);
            painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

            let computed = ComputedStyle::from_theme(&theme);
            let arena = WidgetArena::new();
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            let mut slider = build();
            // b46801d00 moved the Slider track/thumb geometry (`prepared_track`)
            // out of `paint` into `prepare_geometry`; a detached fixture that only
            // paints leaves it at `SliderGeometry::default()` (zero-length track),
            // so every part paints at the origin and no probe pixel moves. Bind +
            // prepare geometry the sanctioned way (docs/geometry-implementation-
            // report.md) before painting; the pixel oracles are unchanged.
            let _bounds_source = crate::common::prepare_widget_geometry(&mut slider, FULL_BOUNDS);
            {
                let mut ctx = PaintCtx::new(
                    &mut painter as &mut dyn Painter,
                    computed.clone(),
                    1.0,
                    widget_id,
                    &arena,
                );
                ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
                slider.paint(&mut ctx, FULL_BOUNDS);
            }

            let mut painted =
                drain_test_painter(painter).expect("test-mode painter must yield surface");
            let canonical = ImageInfo::new(
                (SURFACE_W, SURFACE_H),
                ColorType::RGBA8888,
                skia_safe::AlphaType::Premul,
                None,
            );
            let row_bytes = (SURFACE_W as usize) * 4;
            let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
            let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
            assert!(ok, "Surface::read_pixels failed");
            bytes
        })
    })
}

/// Sample one pixel out of an RGBA buffer.
fn px(buf: &[u8], p: (i32, i32)) -> Rgba {
    let idx = ((p.1 as usize) * (SURFACE_W as usize) + (p.0 as usize)) * 4;
    (buf[idx], buf[idx + 1], buf[idx + 2], buf[idx + 3])
}

/// Two pixels differ on at least one channel by more than 8 (well above raster
/// dithering; well below the blue↔red distance a real override introduces).
fn differ(a: Rgba, b: Rgba) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > 8 || d(a.1, b.1) > 8 || d(a.2, b.2) > 8 || d(a.3, b.3) > 8
}

const PROBE_RED: Color = Color::rgba(0xFF, 0x00, 0x00, 0xFF);
const PROBE_GREEN: Color = Color::rgba(0x00, 0xC0, 0x00, 0xFF);

// ─── Witnesses ────────────────────────────────────────────────────────

/// A `thumb_style` background override moves the THUMB pixel and leaves BOTH
/// track pixels byte-identical to the un-styled base — the override is scoped to
/// its part, not a widget-wide fill.
#[test]
fn thumb_override_moves_only_the_thumb() {
    let base = render_slider(|| Slider::new(Signal::new(0.5)));
    let styled = render_slider(|| {
        Slider::new(Signal::new(0.5))
            .thumb_style(DiscStyle::new().background(Paint::Solid(PROBE_RED)))
    });

    assert!(
        differ(px(&base, THUMB_PX), px(&styled, THUMB_PX)),
        "thumb override must change the thumb pixel (base {:?} vs styled {:?})",
        px(&base, THUMB_PX),
        px(&styled, THUMB_PX),
    );
    assert_eq!(
        px(&base, FILL_PX),
        px(&styled, FILL_PX),
        "thumb override must NOT touch the filled-track pixel",
    );
    assert_eq!(
        px(&base, TRACK_PX),
        px(&styled, TRACK_PX),
        "thumb override must NOT touch the unfilled-track pixel",
    );
}

/// A `track_style` (unfilled) override moves the unfilled-track pixel alone.
#[test]
fn track_override_moves_only_the_unfilled_track() {
    let base = render_slider(|| Slider::new(Signal::new(0.5)));
    let styled = render_slider(|| {
        Slider::new(Signal::new(0.5))
            .track_style(FillStyle::new().background(Paint::Solid(PROBE_RED)))
    });

    assert!(
        differ(px(&base, TRACK_PX), px(&styled, TRACK_PX)),
        "track override must change the unfilled-track pixel",
    );
    assert_eq!(
        px(&base, THUMB_PX),
        px(&styled, THUMB_PX),
        "track override must NOT touch the thumb pixel",
    );
    assert_eq!(
        px(&base, FILL_PX),
        px(&styled, FILL_PX),
        "track override must NOT touch the filled-track pixel",
    );
}

/// A `track_fill_style` (filled) override moves the filled-track pixel alone.
#[test]
fn track_fill_override_moves_only_the_filled_track() {
    let base = render_slider(|| Slider::new(Signal::new(0.5)));
    let styled = render_slider(|| {
        Slider::new(Signal::new(0.5))
            .track_fill_style(FillStyle::new().background(Paint::Solid(PROBE_GREEN)))
    });

    assert!(
        differ(px(&base, FILL_PX), px(&styled, FILL_PX)),
        "track_fill override must change the filled-track pixel",
    );
    assert_eq!(
        px(&base, THUMB_PX),
        px(&styled, THUMB_PX),
        "track_fill override must NOT touch the thumb pixel",
    );
    assert_eq!(
        px(&base, TRACK_PX),
        px(&styled, TRACK_PX),
        "track_fill override must NOT touch the unfilled-track pixel",
    );
}

/// An all-unset part (`FillStyle` / `DiscStyle`) on EVERY part resolves to the token default for
/// every field, so the whole frame is byte-identical to no override — the
/// identity contract (`override = default ⇒ default`).
#[test]
fn identity_override_equals_default() {
    let base = render_slider(|| Slider::new(Signal::new(0.5)));
    let identity = render_slider(|| {
        Slider::new(Signal::new(0.5))
            .track_style(FillStyle::new())
            .track_fill_style(FillStyle::new())
            .thumb_style(DiscStyle::new())
    });
    assert_eq!(
        base, identity,
        "an all-unset part on every part must paint byte-identically to no override",
    );
}

/// The thumb background is a LIVE signal read: binding a `Signal<Paint>` and
/// changing it between paints changes the resolved thumb fill (the resolve is
/// `MaybeSignal::get()` each paint, not a build-time snapshot).
#[test]
fn thumb_background_is_a_live_signal_read() {
    let (before, after) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_style::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_style::accessibility"])
                    .expect("reset after fixture teardown")
            };
            let theme = Theme::light();
            let computed = ComputedStyle::from_theme(&theme);
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            let sig: Signal<Paint> = Signal::new(Paint::Solid(PROBE_RED));
            let mut slider =
                Slider::new(Signal::new(0.5)).thumb_style(DiscStyle::new().background(sig.clone()));
            // Detached fixture: bind + prepare the track geometry once (see the
            // `render_slider` note) so both paints draw the thumb at its real
            // position instead of the origin-collapsed default.
            let _bounds_source = crate::common::prepare_widget_geometry(&mut slider, FULL_BOUNDS);

            let sample = |slider: &Slider| -> Rgba {
                let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
                let surface = surfaces::raster(&info, None, None).expect("surface");
                let mut painter = build_test_painter(surface);
                painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));
                let arena = WidgetArena::new();
                {
                    let mut ctx = PaintCtx::new(
                        &mut painter as &mut dyn Painter,
                        computed.clone(),
                        1.0,
                        widget_id,
                        &arena,
                    );
                    ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
                    slider.paint(&mut ctx, FULL_BOUNDS);
                }
                let mut painted = drain_test_painter(painter).expect("surface");
                let canonical = ImageInfo::new(
                    (SURFACE_W, SURFACE_H),
                    ColorType::RGBA8888,
                    skia_safe::AlphaType::Premul,
                    None,
                );
                let row_bytes = (SURFACE_W as usize) * 4;
                let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
                assert!(painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0)));
                px(&bytes, THUMB_PX)
            };

            let before = sample(&slider);
            sig.set(Paint::Solid(PROBE_GREEN));
            let after = sample(&slider);
            (before, after)
        })
    });

    assert!(
        differ(before, after),
        "changing the bound thumb-background signal must change the next paint's thumb pixel \
         (before {before:?}, after {after:?})",
    );
}
