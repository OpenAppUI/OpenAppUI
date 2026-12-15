//! **Card C7 — the OFF switch track must be VISIBLE against its parent.**
//!
//! RED at HEAD -> GREEN with this card.
//!
//! # The defect (cadence dogfood finding C7)
//!
//! `Switch::paint` fills the track with
//! `mix_color(surface, accent, slide_t)` (`switch.rs:533`). At OFF
//! (`slide_t == 0.0`) that is EXACTLY `surface`, and `surface`
//! (`switch.rs:502-505`) falls back to `contrast_of(computed.color)`
//! (`switch.rs:874-884`) whenever the cascaded background is transparent
//! — which on a light cascade root is **opaque white**. Painted onto a
//! white page that is a white track on a white parent: zero contrast. The
//! ONLY stroke around the track is the focus-gated ring
//! (`switch.rs:593-606`), so an **unfocused OFF switch reads as a lone
//! dark knob floating on the page** — the control's extent, and therefore
//! its affordance, is invisible.
//!
//! The committed `tests/goldens/p4_9_2/switch_off.png` is the proof: a
//! single black dot on an otherwise blank white field.
//!
//! # What this witness asserts (real Skia raster, pixel scan)
//!
//! Paints `switch().value(Signal::new(false))` with the same
//! `ComputedStyle::root_default()` cascade + white-cleared 220x40 raster
//! surface the `p4_9_2` golden producer uses (so the harness reproduces
//! the shipped OFF render byte-for-byte), then:
//!
//! 1. **Premise pin** — a point in the track INTERIOR (right of the OFF
//!    thumb, inside the perimeter band) is still pure surface white, and
//!    so is a point far outside the control. This is what makes the
//!    finding real, and it also makes the witness band-aid-immune: a
//!    "fix" that merely darkens the OFF track FILL (rather than outlining
//!    it) trips this assertion.
//! 2. **The fix** — a 2px band traced along the track rect's perimeter
//!    (thumb neighbourhood excluded) contains a geometry-derived MINIMUM
//!    of non-white pixels on the TOP, BOTTOM and RIGHT edges (roughly
//!    half the shipped hairline's measured ink per band). Stray
//!    anti-aliased pixels cannot satisfy three independent per-band
//!    minimums; only a real outline around the whole track can.
//!
//! Additional op-stream arms (appended, F1 follow-up) pin the rest of the
//! hairline contract: present at ON, alpha-halved with the disabled
//! control, present at a strictly-mid-slide `t` (live spring pinned via a
//! `HeadlessHarness` toggle), and emitted BEFORE the focus ring so the
//! ring composites on top.
//!
//! # AP#18 revert
//!
//! Revert the unconditional `stroke_rrect` hairline in `switch.rs`
//! (immediately after the track fill) -> every perimeter edge collapses
//! back to pure white -> RED (and every op-stream arm loses its hairline).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::ComputedStyle;
use openapp_widget::{Renderable, WidgetArena};
use openapp_widgets::switch;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Surface geometry (identical to the p4_9_2 golden producer) ────────

const SURFACE_W: i32 = 220;
const SURFACE_H: i32 = 40;
const BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// The parent behind the switch. Pure white — the same value the cascade
/// root's `contrast_of(NEUTRAL_TEXT_BLACK)` resolves the switch's
/// `surface` (its OFF track fill) to. THAT COINCIDENCE IS THE DEFECT.
const PAGE_WHITE: (u8, u8, u8, u8) = (0xFF, 0xFF, 0xFF, 0xFF);

/// Per-channel tolerance for "this pixel is still the page white".
/// A 1px border-ink hairline (black at 0x73) over white lands around ~140
/// on its strongest row (delta ~115), so 8 sits far above raster noise and
/// far below the hairline.
const WHITE_TOL: i32 = 8;

/// Mirrors `switch.rs`'s private `THUMB_INSET_FRAC`. Used ONLY to carve
/// the thumb's neighbourhood OUT of the scanned perimeter band, so a
/// black OFF thumb can never be mistaken for the track outline. If this
/// ever drifts from the production constant the test gets STRICTER (a
/// wrong inset only widens/narrows an exclusion zone that the real
/// outline does not need), never falsely green.
const THUMB_INSET_FRAC_MIRROR: f32 = 0.12;

type Rgba = (u8, u8, u8, u8);

/// Paint an OFF switch into a white-cleared raster surface and return
/// `(width, height, rgba_bytes)` plus the surface (for the PNG dump).
fn render_off_switch() -> (Vec<u8>, skia_safe::Surface) {
    let info = skia_safe::ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = skia_safe::surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);
    painter.fill_rect(
        BOUNDS,
        &Paint::Solid(Color::rgba(
            PAGE_WHITE.0,
            PAGE_WHITE.1,
            PAGE_WHITE.2,
            PAGE_WHITE.3,
        )),
    );

    let theme = openapp_style::Theme::light();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, 0); // seed sidecar entry
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        switch(Signal::new(false)).paint(&mut ctx, BOUNDS);
    }
    let mut painted = drain_test_painter(painter).expect("test-mode painter must yield surface");

    let canonical = skia_safe::ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        skia_safe::ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");
    (bytes, painted)
}

fn px(bytes: &[u8], x: i32, y: i32) -> Rgba {
    let idx = ((y as usize) * (SURFACE_W as usize) + (x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

fn is_page_white(p: Rgba) -> bool {
    let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
    d(p.0, PAGE_WHITE.0) <= WHITE_TOL
        && d(p.1, PAGE_WHITE.1) <= WHITE_TOL
        && d(p.2, PAGE_WHITE.2) <= WHITE_TOL
        && d(p.3, PAGE_WHITE.3) <= WHITE_TOL
}

/// The track geometry `Switch::paint` derives (`switch.rs:507-521`):
/// height = `font_size * line_height` clamped into the bounds, width =
/// 1.75x that, origin x = `bounds.x + 3`, vertically centered.
struct TrackGeom {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    /// The OFF thumb's rect, inflated by 2px — excluded from the scan.
    thumb: (f32, f32, f32, f32),
}

fn track_geom() -> TrackGeom {
    let theme = ComputedStyle::root_default();
    let line_h = theme.font_size * theme.line_height;
    // Production uses `.min(..).max(..)` (degenerate-bounds safe); for this
    // harness's fixed 220x40 BOUNDS the bound pair is well-ordered, so
    // `.clamp` is byte-identical (and clippy::manual_clamp-clean).
    // The labeled-control padding box is the stock spacing pack (card
    // `padding-defaults`), read at the root cascade's ramp.
    let pad = openapp_style::defaults::labeled_control_padding(&theme.spacing);
    let track_h = line_h.clamp(1.0, BOUNDS.size.height - (pad.top + pad.bottom));
    let track_w = track_h * 1.75;
    let left = BOUNDS.origin.x + pad.left;
    let top = BOUNDS.origin.y + (BOUNDS.size.height - track_h) / 2.0;

    let inset = track_h * THUMB_INSET_FRAC_MIRROR;
    let thumb_d = (track_h - 2.0 * inset).max(1.0);
    let tl = left + inset;
    let tt = top + inset;
    TrackGeom {
        left,
        top,
        right: left + track_w,
        bottom: top + track_h,
        thumb: (tl - 2.0, tt - 2.0, tl + thumb_d + 2.0, tt + thumb_d + 2.0),
    }
}

impl TrackGeom {
    fn in_inflated_thumb(&self, x: i32, y: i32) -> bool {
        let (l, t, r, b) = self.thumb;
        (x as f32) >= l.floor()
            && (x as f32) <= r.ceil()
            && (y as f32) >= t.floor()
            && (y as f32) <= b.ceil()
    }

    /// Count non-white pixels in the axis-aligned inclusive pixel box,
    /// skipping anything in the inflated thumb neighbourhood.
    fn count_marked(&self, bytes: &[u8], x0: i32, y0: i32, x1: i32, y1: i32) -> usize {
        let mut n = 0;
        for y in y0.max(0)..=y1.min(SURFACE_H - 1) {
            for x in x0.max(0)..=x1.min(SURFACE_W - 1) {
                if self.in_inflated_thumb(x, y) {
                    continue;
                }
                if !is_page_white(px(bytes, x, y)) {
                    n += 1;
                }
            }
        }
        n
    }
}

// SEAM-TEST-TAXONOMY: cell=C7xSwitch-OFF-track-contrast; kind=ship-gate+mechanism-witness; mechanism=Switch::paint strokes an unconditional low-alpha cascaded-foreground hairline around track_rect right after the fill (switch.rs, after the fill_rrect at :535). AP#18: revert the stroke_rrect hairline -> all three perimeter edges collapse to pure white -> RED.
/// Prime the process-global accessibility-prefs signal in a never-dropped
/// scope so every `#[test]` in this binary (they share one singleton
/// worker) can paint without minting the prefs signal in a transient scope.
fn prime_prefs() {
    let prime = SignalScope::new();
    prime.run(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let _ = openapp_style::AccessibilityPreferences::signal();
    });
    std::mem::forget(prime);
}

#[test]
fn off_switch_track_has_a_visible_outline_on_a_white_page() {
    on_main(|| {
        prime_prefs();

        let scope = SignalScope::new();
        scope.run(|| {
            let (bytes, mut surface) = render_off_switch();

            // Dump the frame for the mandatory eyeball pass.
            {
                let data = surface
                    .image_snapshot()
                    .encode(None, skia_safe::EncodedImageFormat::PNG, 100)
                    .expect("encode PNG");
                let dir = openapp_platform::headless::dump_dir("behav_switch_off_track_contrast");
                std::fs::create_dir_all(&dir).expect("create the dump dir");
                std::fs::write(dir.join("c7_switch_off.png"), data.as_bytes()).expect("write dump");
            }

            let g = track_geom();

            // ── 1. Premise pin: the OFF track FILL is (still) page white ──
            // Sample just inside the right end of the track, clear of both
            // the perimeter band and the OFF thumb.
            let interior = (
                (g.right - 5.0).round() as i32,
                ((g.top + g.bottom) / 2.0).round() as i32,
            );
            let interior_px = px(&bytes, interior.0, interior.1);
            assert!(
                is_page_white(interior_px),
                "C7 premise: the OFF track INTERIOR at {interior:?} must remain the \
                 cascaded surface white {PAGE_WHITE:?} (the fix is an OUTLINE, not a \
                 fill change) — saw {interior_px:?}"
            );
            let far = px(&bytes, SURFACE_W - 4, SURFACE_H / 2);
            assert!(
                is_page_white(far),
                "C7 premise: the page far from the switch must be pure white — saw {far:?}"
            );

            // ── 2. The fix: an outline traces the track perimeter ────────
            let l = g.left.floor() as i32;
            let r = g.right.ceil() as i32;
            let t = g.top.floor() as i32;
            let b = g.bottom.ceil() as i32;

            // 2px bands hugging each edge, restricted to the track's span.
            let top_band = g.count_marked(&bytes, l, t - 1, r, t + 1);
            let bottom_band = g.count_marked(&bytes, l, b - 1, r, b + 1);
            let right_band = g.count_marked(&bytes, r - 1, t, r + 1, b);

            // ── Per-band minimums (a real outline, not one stray pixel) ──
            //
            // The pill is FULLY rounded (corner radius = track_h/2), so the
            // top/bottom bands must contain hairline ink along the straight
            // run (track_w - track_h ≈ 12.6px at root_default; the OFF-thumb
            // exclusion eats its left portion) plus the shoulders of both
            // arcs; the right band must contain the right cap's apex, whose
            // arc dwells within 2px of the rightmost column for ~2*sqrt(
            // radius^2 - (radius-2)^2) ≈ 11 rows. The shipped hairline
            // measures top=11 / bottom=6 / right=6 marked pixels on this
            // deterministic raster; the thresholds sit at roughly HALF those
            // floors (a quarter of the straight run, ~15% of the cap
            // height) — ≥2x AA headroom, yet far above the single-stray-
            // pixel bar a raster artifact could fake, and demanded on three
            // INDEPENDENT edges at once.
            let track_w = g.right - g.left;
            let track_h = g.bottom - g.top;
            let min_top_bottom = (((track_w - track_h) * 0.25).floor() as usize).max(2);
            let min_right = ((track_h * 0.15).floor() as usize).max(2);

            assert!(
                top_band >= min_top_bottom
                    && bottom_band >= min_top_bottom
                    && right_band >= min_right,
                "C7: an unfocused OFF switch on a white page paints NO (or a \
                 fragmentary) track outline — the white track is invisible against \
                 the white parent and the control reads as a lone knob. Non-white \
                 pixels found along the track perimeter (track rect ≈ [{l}, {t}]..\
                 [{r}, {b}], thumb neighbourhood excluded): top={top_band}, \
                 bottom={bottom_band}, right={right_band}; required top/bottom >= \
                 {min_top_bottom} (a quarter of the pill's straight run), right >= \
                 {min_right} (~15% of the right cap's height). Expected an \
                 unconditional low-alpha hairline stroked around track_rect \
                 immediately after the track fill (switch.rs)."
            );
        });
    });
}

// ═══════════════════════════════════════════════════════════════════════
// C7 witness-gap arms — the hairline contract beyond the OFF endpoint.
//
// The pixel witness above proves the OFF endpoint (where the defect was
// visible). These arms pin the REST of the hairline contract from the
// recorded op-stream: present at ON, dimmed with the disabled control,
// present at a strictly-mid-slide `t`, and emitted BEFORE the focus ring
// (so the alpha-200 ring composites OVER the border-ink hairline — the
// stroke order in `switch.rs` is load-bearing and must never flip).
// ═══════════════════════════════════════════════════════════════════════

use openapp_paint::test_support::mock::{MockPainter, PaintCall};

/// The hairline's identifying alpha: the track outline is THE derived border
/// ink (`defaults::border` — `on_background` at the stock border token; it was
/// the cascaded foreground at a private 64). If production drifts,
/// `expect_hairline` panics loudly (never a silent pass).
fn track_hairline_alpha() -> u8 {
    openapp_style::LineScale::baseline().border
}

/// Record a `Switch` paint into a `MockPainter` op-stream through the SAME
/// direct-`PaintCtx` seam (root-default cascade, seeded pseudo-state
/// sidecar) as [`render_off_switch`] — only the backend differs (op
/// recorder instead of Skia raster).
fn record_switch_ops(value: bool, disabled: bool, focused: bool) -> MockPainter {
    let theme = openapp_style::Theme::light();
    let mut painter = MockPainter::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // These are immutable component inputs.
    let bits = if focused {
        openapp_widget::pseudo::FOCUS
    } else {
        0
    } | if disabled {
        openapp_widget::pseudo::DISABLED
    } else {
        0
    };
    let arena = WidgetArena::for_detached_paint(widget_id, bits);
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &theme,
            1.0,
            widget_id,
            &arena,
        );
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        openapp_widgets_testkit::paint_node(
            &mut ctx,
            &switch(Signal::new(value)).disabled(disabled),
            BOUNDS,
        );
    }
    painter
}

/// Every solid `StrokeRrect` in the op-stream, with its op index.
fn solid_stroke_rrects(painter: &MockPainter) -> Vec<(usize, Rect, Color)> {
    painter
        .calls
        .iter()
        .enumerate()
        .filter_map(|(i, call)| match call {
            PaintCall::StrokeRrect {
                rect,
                paint: Paint::Solid(c),
                ..
            } => Some((i, *rect, *c)),
            _ => None,
        })
        .collect()
}

/// The track hairline in the op-stream, selected by TWO identifying
/// properties (never by stream position): its color — the `on_background`
/// role of the app theme the standalone `PaintCtx` seeds (`Theme::light()`)
/// at `alpha` — AND its rect (the derived track rect from [`track_geom`]).
/// Returns the op index; panics loudly with the full op-stream if absent.
fn expect_hairline(painter: &MockPainter, alpha: u8) -> usize {
    let fg = openapp_style::Theme::light().on_background;
    let expect = Color::rgba(fg.r(), fg.g(), fg.b(), alpha);
    let g = track_geom();
    let strokes = solid_stroke_rrects(painter);
    for (i, rect, c) in &strokes {
        let geom_ok = (rect.origin.x - g.left).abs() < 0.5
            && (rect.origin.y - g.top).abs() < 0.5
            && (rect.origin.x + rect.size.width - g.right).abs() < 0.5
            && (rect.origin.y + rect.size.height - g.bottom).abs() < 0.5;
        if *c == expect && geom_ok {
            return *i;
        }
    }
    panic!(
        "C7: no track hairline StrokeRrect — expected a solid stroke of the \
         on_background role at alpha {alpha} ({expect:?}) on the track rect \
         [{}, {}]..[{}, {}]; solid strokes recorded = {strokes:?}; full op \
         stream = {:?}",
        g.left, g.top, g.right, g.bottom, painter.calls
    );
}

/// (a) ON-state: the hairline is UNCONDITIONAL — it must also be stroked
/// when the track is filled with the accent (a state-gated outline would
/// pop in/out during the toggle animation).
#[test]
fn on_switch_track_keeps_the_hairline() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let painter = record_switch_ops(true, false, false);
            let _ = expect_hairline(&painter, track_hairline_alpha());
        });
    });
}

/// (c) Disabled: the hairline dims WITH the control — card `w3-03`: the
/// whole switch composites in ONE layer at the theme's `disabled_opacity`
/// (the runtime's state layer), so the hairline keeps its own alpha and is
/// stroked INSIDE that layer: a disabled OFF switch keeps a (fainter) visible
/// extent instead of either vanishing or shouting at full strength.
#[test]
fn disabled_switch_dims_the_hairline_with_the_control() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            // Enabled baseline: full track_hairline_alpha, no layer.
            let enabled = record_switch_ops(false, false, false);
            let _ = expect_hairline(&enabled, track_hairline_alpha());
            assert!(
                !enabled
                    .calls
                    .iter()
                    .any(|c| matches!(c, PaintCall::PushLayer { .. })),
                "an enabled switch paints in no dim layer"
            );

            // Disabled: the SAME hairline, inside ONE layer at the token.
            let disabled = record_switch_ops(false, true, false);
            let at = expect_hairline(&disabled, track_hairline_alpha());
            let token = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
            let layers: Vec<(usize, f32)> = disabled
                .calls
                .iter()
                .enumerate()
                .filter_map(|(i, c)| match c {
                    PaintCall::PushLayer { opacity } => Some((i, *opacity)),
                    _ => None,
                })
                .collect();
            let pop = disabled
                .calls
                .iter()
                .rposition(|c| matches!(c, PaintCall::PopLayer))
                .expect("the disabled layer is closed");
            assert!(
                layers.len() == 1
                    && (layers[0].1 - token).abs() < 1e-6
                    && layers[0].0 < at
                    && at < pop,
                "C7 disabled arm: a disabled switch strokes its hairline inside ONE layer at the \
                 theme's disabled_opacity ({token}); layers = {layers:?}, hairline op {at}, last \
                 pop {pop}"
            );
        });
    });
}

/// (d) ORDERING pin: when focused, the hairline `StrokeRrect` is emitted
/// BEFORE the focus-ring `StrokeRrect`, so the ring composites OVER the
/// border-ink hairline. Flipping the order in `switch.rs` would
/// tint the ring with the hairline drawn on top — this arm makes that
/// flip RED. The ring is identified by the production focus-ring palette
/// (`defaults::focus_outline`); the standalone `PaintCtx`
/// seam seeds `app_theme` with the resolved `Theme::light()`, so the LIGHT
/// entry is the one stroked.
#[test]
fn focused_switch_strokes_hairline_before_focus_ring() {
    on_main(|| {
        prime_prefs();
        let scope = SignalScope::new();
        scope.run(|| {
            let painter = record_switch_ops(false, false, true);
            let hairline_idx = expect_hairline(&painter, track_hairline_alpha());

            let ring = openapp_style::defaults::focus_outline(&openapp_style::Theme::light()).resolve(&openapp_style::Theme::light()).color;
            let strokes = solid_stroke_rrects(&painter);
            let ring_idx = strokes
                .iter()
                .find(|(_, _, c)| *c == ring)
                .map(|(i, _, _)| *i)
                .unwrap_or_else(|| {
                    panic!(
                        "C7 ordering arm: a FOCUSED switch must stroke the \
                         focus ring ({ring:?}, defaults::focus_outline(&Theme::light()).resolve(&Theme::light()).color under \
                         the default light app theme); solid strokes recorded \
                         = {strokes:?}"
                    )
                });

            assert!(
                hairline_idx < ring_idx,
                "C7 ordering pin: the track hairline (op #{hairline_idx}) must \
                 be emitted BEFORE the focus ring (op #{ring_idx}) so the \
                 alpha-200 ring composites OVER the border-ink hairline; the \
                 recorded order is flipped, which would tint the focus ring. \
                 The hairline-before-ring order in switch.rs is load-bearing."
            );
        });
    });
}

// ─── (b) Mid-slide: the hairline persists at a strictly-interior t ──────
//
// Drives a REAL user toggle through a live `HeadlessHarness` (real pointer
// dispatch installs the animation scope; `advance()` ticks
// `Runtime::advance_animations`, the only way the spring's value moves),
// then samples frames until one is pinned with the thumb centroid STRICTLY
// between its OFF and ON resting centroids (>= 1px inside both) while the
// spring reports `is_animating` — that pair proves `slide_t` was strictly
// inside (0, 1) for that frame (endpoint paints put the centroid exactly ON
// a resting position; the overshoot clamp can never fake an interior
// centroid). The pinned frame's op-stream must carry the hairline.
//
// macOS-gated like every `HeadlessHarness` consumer in this suite
// (`apiadv_o_retoggle_mid_animation.rs`).
#[cfg(target_os = "macos")]
mod mid_slide {
    use std::time::Duration;

    use openapp_geo::{Point, Size};
    type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
    use openapp_paint::test_support::mock::{MockPainter, PaintCall};
    use openapp_platform::headless::HeadlessHarness;
    use openapp_platform::{Modifiers, MouseButton, WindowId};
    use openapp_signals::{Signal, SignalScope};
    use openapp_widget::animation::set_reduce_motion_for_test;
    use openapp_widget::WidgetApp;
    use openapp_widgets::{switch, Switch};

    use crate::behav_switch_off_track_contrast::{
        expect_hairline, track_hairline_alpha, THUMB_INSET_FRAC_MIRROR,
    };
    use crate::common::{on_main, paint_into_mock};

    // Mirrors the `apiadv_o_retoggle_mid_animation.rs` switch harness: a
    // generous window with the switch at the top-left, and a hit point
    // comfortably inside the control.
    const WIN: Size = Size {
        width: 260.0,
        height: 140.0,
    };
    const HIT: Point = openapp_geo::space::Point::new(12.0, 12.0);

    /// Run `f` against the LIVE, arena-registered `Switch`.
    fn with_live_switch<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&Switch) -> R) -> R {
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let id = rt
            .find(openapp_platform::query::Query::of::<Switch>())
            .first()
            .copied()
            .expect("no `Switch` in the live arena");
        let arena = rt.arena();
        let w = arena.get(id).unwrap();
        let sw = (w as &dyn std::any::Any)
            .downcast_ref::<Switch>()
            .expect("downcast live arena widget to Switch");
        f(sw)
    }

    /// All `FillRrect` rects in the op-stream (the track + the thumb).
    fn fill_rects(mock: &MockPainter) -> Vec<Rect> {
        mock.calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect()
    }

    /// From one recorded frame: `(thumb_centroid_x, off_rest_x, on_rest_x)`.
    /// The track is the widest fill; the thumb is the other fill. The
    /// resting centroids derive from the track rect + the mirrored
    /// `THUMB_INSET_FRAC` — the same derivation `switch.rs` uses.
    fn thumb_centroid_and_rests(mock: &MockPainter) -> Option<(f32, f32, f32)> {
        let fills = fill_rects(mock);
        let track = fills
            .iter()
            .max_by(|a, b| a.size.width.partial_cmp(&b.size.width).unwrap())
            .copied()?;
        let thumb = fills
            .iter()
            .find(|r| r.size.width < track.size.width - 0.5)
            .copied()?;
        let h = track.size.height;
        let inset = h * THUMB_INSET_FRAC_MIRROR;
        let thumb_d = (h - 2.0 * inset).max(1.0);
        let off_rest = track.origin.x + inset + thumb_d / 2.0;
        let on_rest = track.origin.x + track.size.width - inset - thumb_d / 2.0;
        Some((thumb.origin.x + thumb.size.width / 2.0, off_rest, on_rest))
    }

    /// (b) Pin a frame with `slide_t` strictly inside (0, 1) and assert the
    /// hairline is stroked in THAT frame.
    #[test]
    fn mid_slide_switch_keeps_the_hairline() {
        on_main(|| {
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
            set_reduce_motion_for_test(false);

            let state = Signal::<bool>::new(false);
            let app = WidgetApp::new_once(move || WidgetApp::root(switch(state)));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = WIN;
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            // One real toggle OFF -> ON: launches the underdamped spring.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = HIT;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let p: Point = __w606_input_1;

                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
            };

            // Sample in 8ms steps (far finer than the spring's settle time)
            // until a frame is strictly interior. The 600-step cap (~4.8s of
            // virtual time) mirrors the retoggle witness's settle cap.
            let mut pinned: Option<(MockPainter, f32, f32, f32)> = None;
            for _ in 0..600 {
                h.advance(Duration::from_millis(8));
                let animating = with_live_switch(&h, |sw| sw.slide_animating_for_test());
                if !animating {
                    break; // settled without ever being pinned -> fail below
                }
                let mock = with_live_switch(&h, |sw| {
                    let scope = SignalScope::new();
                    scope
                        .run(|| paint_into_mock(sw, crate::behav_switch_off_track_contrast::BOUNDS))
                });
                if let Some((centroid, off_rest, on_rest)) = thumb_centroid_and_rests(&mock) {
                    if centroid > off_rest + 1.0 && centroid < on_rest - 1.0 {
                        pinned = Some((mock, centroid, off_rest, on_rest));
                        break;
                    }
                }
            }

            let (mock, centroid, off_rest, on_rest) = pinned.expect(
                "C7 mid-slide arm: the spring never produced a frame with the \
                 thumb centroid strictly between its OFF and ON resting \
                 centroids while animating — the mid-slide premise (slide_t \
                 strictly inside (0, 1)) could not be pinned",
            );

            // The premise held (t strictly interior) — now the contract: the
            // hairline is stroked in exactly that mid-slide frame.
            let _ = expect_hairline(&mock, track_hairline_alpha());

            // Anchor the premise in the failure output too.
            assert!(
                centroid > off_rest && centroid < on_rest,
                "pinned centroid {centroid} must sit strictly between the \
                 resting centroids [{off_rest}, {on_rest}]"
            );
        });
    }
}
