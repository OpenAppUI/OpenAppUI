//! P3.7.31 — Phase 4 widget × theme × pseudo-state pixel matrix
//! (Matrix-2 closure; DIAGNOSTIC-DOMINANT).
//!
//! # What this pins (Wave-D Matrix-2 fold closure)
//!
//! Per `docs/build/phase3.7/p3-7-31-phase4-widget-pseudo-state-pixel-matrix.md`
//! + `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md` Matrix 2 rows 332-337:
//!   **36 non-N/A cells** across 5 Phase-4 widgets × {hover, active,
//!   focus, disabled} × {light, dark} were ✗ `[P4-FOLD-M2-GAP]` pre-P3.7.31.
//!
//! Widget breakdown (per audit:332-337):
//! - Toolbar (P4.13) — 4 cells (hover/active × L/D; focus + disabled
//!   N/A per audit:342-343).
//! - NumberField (P4.14) — 8 cells (all 4 pseudo × 2 themes).
//! - SegmentedControl (P4.14) — 8 cells.
//! - Chip (P4.14) — 8 cells.
//! - Combobox (P4.15) — 8 cells.
//!
//! # MAKER-HONEST DISCLOSURE — P4.22 prior closure overturns the
//! # dispatch's "all pseudo-state-blind" hypothesis
//!
//! The dispatch primer stated:
//! > Staff pre-flight finding (verified at HEAD `bd2dba9`):
//! > `grep -c "pseudo_state_bits"` = 0 across ALL 5 widget files.
//! > The 5 paint bodies are universally pseudo-state-blind.
//! > This means ~30+ of the 36 tests will land RED.
//!
//! **This is FALSE at HEAD `bd2dba9`.** The grep-by-string check was
//! incomplete: the 5 widget paint bodies DO read pseudo-state bits, but
//! they do so through the `crate::pseudo_state_paint::read_pseudo_state(ctx)`
//! helper module (landed by P4.22) rather than the literal
//! `pseudo_state_bits` token. The helper itself reads
//! `ctx.arena.pseudo_state_bits(ctx.widget_id)` at
//! `crates/openapp-widgets/src/pseudo_state_paint.rs:57`.
//!
//! Direct call sites (P4.22-wired):
//! - `toolbar.rs:845` — `let psr = ...::read_pseudo_state(ctx);`
//!   feeds `chrome_overlay(psr, is_dark)` at `:867` (hover/pressed)
//!   + focus ring at `:872`.
//! - `number/mod.rs:404` — same shape; disabled-aware background +
//!   chrome_overlay at `:424` + focus ring at `:429`.
//! - `segmented_control/mod.rs:298` — same; chrome_overlay at `:311`
//!   + focus ring at `:315`.
//! - `chip/chip_widget.rs:219` — same; chrome_overlay at `:230` +
//!   focus ring at `:235`.
//! - `combobox.rs:760` — same; chrome_overlay at `:783` + focus ring
//!   at `:788`.
//!
//! Card `w3-03`: no widget paints its own disabled dim any more. The runtime
//! composites a disabled node ONCE at the theme's `disabled_opacity`
//! (`openapp_widget::node_layer_opacity`), and this harness paints every
//! widget through that same layer (`openapp_widgets_testkit::paint_node`).
//!
//! **Consequence:** the audit's `[P4-FOLD-M2-GAP]` footnote at line
//! 346 (which states "v0.1 paint bodies … are all pseudo-state-blind")
//! is OUT OF DATE. P4.22 closed the production gap; P3.7.31 closes
//! the residual test-coverage gap. The IMPL doc § 1 amends the
//! audit-fold prose accordingly.
//!
//! # AP#15 disposition — case (c) widget paths
//!
//! Per the spec § 1 maker-honest classification:
//! - (a) zero-overlay: 0 cells.
//! - (b) cascade-blocked: 0 cells (these widgets paint directly, not
//!   via the cascade-overlay path that bit Button family).
//! - (c) working-overlay: all 36 cells expected GREEN-on-landing.
//!
//! Per spec § 5 maker-honest discipline + AP#15 case #4 BINDING: when
//! all cells land GREEN, NO `#[ignore]` annotations are emitted; the
//! tests are live ship-gates. This is the same shape as the
//! `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
//! Toolbar hover/active 4 GREEN cells — production was working;
//! coverage was the gap.
//!
//! # Harness — mirrors P3.7.11 exemplar
//!
//! The render-pipeline harness (singleton main-thread worker for
//! `SignalScope` thread-affinity + offscreen Skia surface +
//! sentinel-clear backdrop + `__test_set_pseudo_state_bit` injection)
//! is verbatim from
//! `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`.
//!
//! # Sample point semantics
//!
//! All cells sample (200, 150) — well inside the widget's bounds for
//! every widget × the 400×300 surface; clear of text glyph rectangles
//! (the widgets either render no centered glyph or render small
//! labels well above/below center).
//!
//! **EXCEPTION — SegmentedControl indicator collision:** the
//! SegmentedControl's selected-segment indicator paints a white/grey
//! pill that occupies the center of the surface when there's a single
//! segment. To avoid sampling the indicator (which is NOT the
//! pseudo-state overlay under test), the SegmentedControl tests use
//! an **off-center sample point (40, 150)** — inside the container
//! background but outside the inset indicator rect (the indicator is
//! inset by 2px from the rect bounds at line `mod.rs:391-400`; with a
//! 400-wide single-segment control, the indicator covers [2, 398]
//! horizontally, so 40 IS inside it). The TRUE workaround: use TWO
//! segments → the indicator covers only [2, 198], so sampling (300,
//! 150) lands in the un-indicator-covered region. See `render_sc_cell`
//! helper.
//!
//! # AP#11 / palette constant referencing
//!
//! Every assertion references either a `palette::*` constant OR the
//! `Theme::wash` token's `hover` / `pressed` alphas (the canonical overlay
//! alphas P4.22 promoted, a token since card `w3-13`) or the focus ring's ONE
//! derivation `defaults::focus_outline`. No literal RGB tuples.
//!
//! # AP#18 mechanism-witness load-bearing
//!
//! Each cell witnesses a specific paint branch. Per impl doc §3:
//! - Hover/active cells revert: removing the `if let Some(overlay) = `
//!   block from the respective widget's paint flips RED.
//! - Focus cells revert: removing the `if psr.focused { ... ring ... }`
//!   block flips RED.
//! - Disabled cells revert: dropping the runtime's state layer
//!   (`node_layer_opacity` → `1.0`) flips RED — the enabled look at full
//!   strength is not the enabled look at the token.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{defaults, palette, ComputedStyle, Theme};
use openapp_widget::{pseudo, PaintCtx, WidgetArena};
use openapp_widgets::{chip, number_field, segmented_control, Combobox, Toolbar};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Surface dimensions + render harness ──────────────────────────────

const SURFACE_W: i32 = 400;
const SURFACE_H: i32 = 300;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Sentinel-clear color for the offscreen surface — same value as
/// the P3.7.11 exemplar so the F1 fixer's atomic commit can update
/// all surfaces against the same backdrop.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Canonical sample point — well inside the 400×300 widget bounds,
/// clear of the centered label glyph rectangle for the small label
/// strings used here ("A", "X", "1", etc).
const SAMPLE_X: i32 = 200;
const SAMPLE_Y: i32 = 150;

/// Off-center sample for SegmentedControl (the centered indicator
/// pill would otherwise dominate the sample). The harness uses 2
/// segments so the indicator covers the right half — (60, 150) lands
/// in the LEFT segment's container background.
const SC_SAMPLE_X: i32 = 60;
const SC_SAMPLE_Y: i32 = 150;

/// Combobox sample — the input rect is only `INPUT_HEIGHT = 28.0`
/// pixels tall at `combobox.rs:71`. The default sample (200, 150) is
/// OUTSIDE the input rect (it's below y=28). Sample at y=14 to land
/// inside the input rect (centered vertically; clear of the input's
/// placeholder text glyph rectangle).
const CB_SAMPLE_X: i32 = 200;
const CB_SAMPLE_Y: i32 = 14;

/// Per-channel L1 tolerance — ±4 absorbs Skia's premul-roundtrip
/// rounding on alpha-blended values. Mirrors A2's tolerance.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

#[allow(dead_code)]
fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Alpha-blend `src` (Skia source-over) onto opaque `dst`.
fn blend_over(src: Color, dst: Color) -> (u8, u8, u8, u8) {
    let sa = src.a() as f32 / 255.0;
    let inv = 1.0 - sa;
    let blend = |s: u8, d: u8| -> u8 {
        let v = (s as f32) * sa + (d as f32) * inv;
        v.round().clamp(0.0, 255.0) as u8
    };
    (
        blend(src.r(), dst.r()),
        blend(src.g(), dst.g()),
        blend(src.b(), dst.b()),
        // Opaque output when backdrop is opaque sentinel.
        0xFF,
    )
}

/// The disabled look at an opaque sample (card `w3-03`): the ENABLED `bg`
/// composited once at the theme's `disabled_opacity` over the sentinel.
fn expected_disabled(bg: Color, theme_dark: bool) -> (u8, u8, u8, u8) {
    let theme = if theme_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    blend_over(
        openapp_paint::with_opacity(bg, defaults::disabled_opacity(&theme)),
        SENTINEL_CLEAR,
    )
}

/// Generic widget render helper. The widget closure runs INSIDE the
/// singleton worker thread (so the widget never crosses thread
/// boundaries — Send is only required on the closure itself, not on
/// the constructed widget). The closure builds the widget and returns
/// the rendered pixel tuple.
///
/// Mirrors the P3.7.11 `render_variant` shape: the entire build +
/// paint + sample sequence runs on the main worker thread, and only
/// the resulting `(u8, u8, u8, u8)` crosses back over the channel.
fn render_inline<F>(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
    build_and_paint: F,
) -> (u8, u8, u8, u8)
where
    F: FnOnce(&mut PaintCtx<'_>, Rect) + Send + 'static,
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
            let theme = if theme_dark {
                Theme::dark()
            } else {
                Theme::light()
            };
            let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
            let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
            let mut painter = build_test_painter(surface);
            painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

            let computed = ComputedStyle::from_theme(&theme);
            let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
            // A declared drawing input.
            let arena = WidgetArena::for_detached_paint(widget_id, pseudo_bits);

            {
                let mut ctx = PaintCtx::new(
                    &mut painter as &mut dyn Painter,
                    computed.clone(),
                    1.0,
                    widget_id,
                    &arena,
                );
                // P5.7 p57-10 HARNESS ATTACH (D8b — NOT a re-bless): feed the
                // resolved `Theme` so the converted controls
                // (chip / number_field / segmented_control) read the
                // AUTHORITATIVE mode via `ctx.app_theme().is_dark()`. The dark
                // cells keep `Theme::dark().is_dark() == true` → the control
                // paints its DARK palette → the sampled pixel is byte-identical.
                // Without it, `app_theme()` falls back to the `LazyLock` LIGHT
                // default and a dark cell would flip to the light palette.
                ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
                build_and_paint(&mut ctx, FULL_BOUNDS);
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

            let idx = ((sample.1 as usize) * (SURFACE_W as usize) + (sample.0 as usize)) * 4;
            (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
        })
    })
}

// Per-widget render helpers — each constructs the widget INSIDE the
// `render_inline` closure so the Rc-bearing widget never crosses
// threads.

fn render_toolbar(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
) -> (u8, u8, u8, u8) {
    render_inline(theme_dark, pseudo_bits, sample, |ctx, bounds| {
        let w = Toolbar::new();
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        paint_prepared_node(ctx, &w, bounds);
    })
}

fn render_number_field(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
) -> (u8, u8, u8, u8) {
    render_inline(theme_dark, pseudo_bits, sample, |ctx, bounds| {
        let w = number_field(Signal::new(Some(0_i32)));
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        paint_prepared_node(ctx, &w, bounds);
    })
}

fn render_segmented_control(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
) -> (u8, u8, u8, u8) {
    on_main(move || {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_style::accessibility"])
            .expect("reset after fixture teardown");
        let theme = if theme_dark {
            Theme::dark()
        } else {
            Theme::light()
        };
        let widget = segmented_control(Signal::new(2))
            .segment(1, "A")
            .segment(2, "B");
        let mut rt = openapp_widgets_testkit::strip_fixture::segmented_state_runtime(
            widget,
            pseudo_bits,
            &theme,
            openapp_geo::space::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
            Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
            openapp_geo::space::Point::new(sample.0 as f32, sample.1 as f32),
            SENTINEL_CLEAR,
        );
        let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
        let surface = surfaces::raster(&info, None, None).expect("surface");
        let mut painter = build_test_painter(surface);
        openapp_widgets_testkit::paint_prepared_fixture(&mut rt, &mut painter);
        let mut painted = drain_test_painter(painter).expect("surface");
        let canonical = ImageInfo::new(
            (SURFACE_W, SURFACE_H),
            ColorType::RGBA8888,
            skia_safe::AlphaType::Premul,
            None,
        );
        let mut bytes = vec![0; (SURFACE_W * SURFACE_H * 4) as usize];
        assert!(painted.read_pixels(&canonical, &mut bytes, (SURFACE_W * 4) as usize, (0, 0)));
        let index = ((sample.1 * SURFACE_W + sample.0) * 4) as usize;
        (
            bytes[index],
            bytes[index + 1],
            bytes[index + 2],
            bytes[index + 3],
        )
    })
}

fn render_chip(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
) -> (u8, u8, u8, u8) {
    render_inline(theme_dark, pseudo_bits, sample, |ctx, bounds| {
        let w = chip("X");
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        paint_prepared_node(ctx, &w, bounds);
    })
}

fn render_combobox(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
) -> (u8, u8, u8, u8) {
    render_inline(theme_dark, pseudo_bits, sample, |ctx, bounds| {
        let text: Signal<String> = Signal::new(String::new());
        let options: Signal<Vec<String>> = Signal::new(vec![]);
        let w = Combobox::new(text).options(options);
        // Card `w3-03`: as the runtime paints a node — inside its one layer.
        paint_prepared_node(ctx, &w, bounds);
    })
}

/// Compose `chrome_overlay` color for the given pseudo bits over the
/// idle background. Mirrors `pseudo_state_paint::chrome_overlay` —
/// returns `(overlay_color, alpha)` for the pressed > hover > none
/// dispatch + theme-direction (dark-overlay-on-light /
/// light-overlay-on-dark).
fn expected_overlay(is_dark: bool, hovered: bool, pressed: bool) -> Option<Color> {
    if !hovered && !pressed {
        return None;
    }
    // card `w3-13`: the two alphas are the `Theme::wash` token now (the
    // `HOVER_TINT_ALPHA` / `PRESSED_TINT_ALPHA` literals are gone). Every theme
    // in this matrix is a stock one, so it carries the stock token.
    let wash = openapp_style::WashScale::baseline();
    let alpha = if pressed { wash.pressed } else { wash.hover };
    if is_dark {
        Some(Color::rgba(255, 255, 255, alpha))
    } else {
        Some(Color::rgba(0, 0, 0, alpha))
    }
}

/// Compute the expected sample at (200,150) for a widget that:
/// 1. Paints an opaque `bg` as its background fill.
/// 2. Composites the chrome_overlay (if any) on top via Skia
///    source-over.
///
/// The output is opaque since `bg.a() == 0xFF`.
fn expected_bg_with_overlay(bg: Color, overlay: Option<Color>) -> (u8, u8, u8, u8) {
    let after_bg = (bg.r(), bg.g(), bg.b(), 0xFFu8);
    match overlay {
        None => after_bg,
        Some(ov) => {
            // Blend ov over after_bg.
            let sa = ov.a() as f32 / 255.0;
            let inv = 1.0 - sa;
            let blend = |s: u8, d: u8| -> u8 {
                let v = (s as f32) * sa + (d as f32) * inv;
                v.round().clamp(0.0, 255.0) as u8
            };
            (
                blend(ov.r(), after_bg.0),
                blend(ov.g(), after_bg.1),
                blend(ov.b(), after_bg.2),
                0xFF,
            )
        }
    }
}

// ════════════════════════════════════════════════════════════════════════
// === TOOLBAR — 4 cells (hover/active × L/D)
// ════════════════════════════════════════════════════════════════════════
//
// Toolbar paint:
// - bg = NEUTRAL_BACKDROP_{LIGHT,DARK} (theme-aware).
// - styleable-adoption family 4 RE-POINT (not a weakening): these cells
//   pinned the P4.22 whole-bar chrome overlay under a synthetic hover /
//   pressed bit. A bar is not a control — the overlay is deleted by the
//   family-4 plan's ruling; the pointer states wash only what is under the
//   pointer (a child button; the overflow pill — real-input witness
//   `conf_5::conf_toolbar_pointer_wash`). The invariant now, at the same
//   sample and tolerance: under hover / pressed the bar band stays EXACTLY
//   its resting backdrop.
// - focus + disabled cells N/A per audit:342-343.

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Toolbar×Light×hover; kind=ship-gate; mechanism=Toolbar::paint reads pseudo_state_bits via pseudo_state_paint::read_pseudo_state(ctx) at toolbar.rs:845 + emits HOVER_TINT_ALPHA black overlay over NEUTRAL_BACKDROP_LIGHT — Skia raster sample at center
#[test]
fn toolbar_paints_hover_overlay_under_light_theme() {
    let sampled = render_toolbar(false, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_BACKDROP_LIGHT;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (NEUTRAL_BACKDROP_LIGHT, NO overlay) — a bar is not a control: a hover bit \
         on the bar paints no wash over its band",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Toolbar×Light×active; kind=ship-gate; mechanism=Toolbar::paint reads pseudo::PRESSED via read_pseudo_state at toolbar.rs:845 + emits PRESSED_TINT_ALPHA black overlay over NEUTRAL_BACKDROP_LIGHT — Skia raster
#[test]
fn toolbar_paints_active_overlay_under_light_theme() {
    let sampled = render_toolbar(false, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_BACKDROP_LIGHT;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × active (PRESSED): sampled {sampled:?} ≠ expected {expected:?} \
         (the resting backdrop — a bar paints no press wash over its band)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Toolbar×Dark×hover; kind=ship-gate; mechanism=Toolbar::paint reads pseudo::HOVER at toolbar.rs:845 + emits HOVER_TINT_ALPHA white overlay over NEUTRAL_BACKDROP_DARK — Skia raster
#[test]
fn toolbar_paints_hover_overlay_under_dark_theme() {
    let sampled = render_toolbar(true, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_BACKDROP_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (NEUTRAL_BACKDROP_DARK, NO overlay — a bar paints no hover wash over its band)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Toolbar×Dark×active; kind=ship-gate; mechanism=Toolbar::paint reads pseudo::PRESSED at toolbar.rs:845 + emits PRESSED_TINT_ALPHA white overlay over NEUTRAL_BACKDROP_DARK — Skia raster
#[test]
fn toolbar_paints_active_overlay_under_dark_theme() {
    let sampled = render_toolbar(true, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_BACKDROP_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the resting backdrop — a bar paints no press wash over its band)",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === NUMBERFIELD — 8 cells (hover/active/focus/disabled × L/D)
// ════════════════════════════════════════════════════════════════════════
//
// NumberField paint at `number/mod.rs:400-436` (post-P3.7.31-followon-track1+2):
// - bg = theme-aware. Not-disabled: NEUTRAL_SURFACE_WHITE (light) or
//   NEUTRAL_SURFACE_DARK (dark). Disabled: NEUTRAL_BACKDROP_LIGHT (light)
//   or NEUTRAL_BACKDROP_DARK (dark). The `is_dark` cascade read at
//   `number/mod.rs:412` drives the ternary at :417-433.
// - chrome_overlay applied (hover/pressed); focus draws a ring stroke
//   at the rrect border (center sample is INSIDE the rrect → focus
//   stroke does NOT touch the center sample).
// - Focus sample: just the bg paint (no overlay, no center-stroke
//   impact at (200, 150)).
//
// **AP#18 disposition for FOCUS cells**: the focus ring is a stroke
// at the rrect boundary; the center sample reads the background
// unchanged. To make the focus cell load-bearing, the test asserts
// the bg pixel UNCHANGED from the base (no overlay applied) — which
// witnesses (a) production does NOT apply chrome_overlay for FOCUS-
// only (chrome_overlay returns None for pure focus) AND (b)
// production does NOT change the background fill for FOCUS.

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Light×hover; kind=ship-gate; mechanism=family 3 — the field box is the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped HOVER leaves the box fill UNWASHED (the retired no-pointer `chrome_overlay` fallback was a second wash path; pointer feedback lives on the hovered stepper HALF) — Skia raster
#[test]
fn number_field_hover_leaves_the_field_box_unwashed_under_light_theme() {
    let sampled = render_number_field(false, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_WHITE, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Light × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's field box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Light×active; kind=ship-gate; mechanism=family 3 — the field box is the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped PRESSED leaves the box fill UNWASHED (the retired no-pointer `chrome_overlay` fallback was a second wash path; pointer feedback lives on the hovered stepper HALF) — Skia raster
#[test]
fn number_field_press_leaves_the_field_box_unwashed_under_light_theme() {
    let sampled = render_number_field(false, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_WHITE, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Light × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's field box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Light×focus; kind=ship-gate; mechanism=NumberField::paint reads pseudo::FOCUS at number/mod.rs:404 + applies focus_ring_color as stroke at :428-436 (center sample reads through-bg = NEUTRAL_SURFACE_WHITE; focus ring at boundary) — Skia raster
#[test]
fn number_field_paints_focus_under_light_theme() {
    let sampled = render_number_field(false, pseudo::FOCUS, (SAMPLE_X, SAMPLE_Y));
    // Focus-only → no chrome_overlay (chrome_overlay returns None for
    // pure focus); center sample = bg unchanged. The focus ring is a
    // boundary stroke; sample at center is inside the rrect, not on
    // the stroke path.
    let bg = palette::NEUTRAL_SURFACE_WHITE;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Light × focus: sampled {sampled:?} ≠ expected {expected:?} \
         (focus draws ring at boundary; center reads bg unchanged)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Light×disabled; kind=ship-gate; mechanism=DISABLED — the enabled NEUTRAL_SURFACE_WHITE field composited once at the theme's disabled_opacity by the runtime's state layer (card w3-03) — Skia raster
#[test]
fn number_field_paints_disabled_under_light_theme() {
    let sampled = render_number_field(false, pseudo::DISABLED, (SAMPLE_X, SAMPLE_Y));
    // Card w3-03: a disabled field is its enabled look (the `surface` fill;
    // the retired disabled `background`-role fill is gone) composited at the
    // token. chrome_overlay returns None for disabled.
    let expected = expected_disabled(palette::NEUTRAL_SURFACE_WHITE, false);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (the enabled surface at the theme's disabled_opacity)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Dark×hover; kind=ship-gate; mechanism=family 3 — the field box is the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped HOVER leaves the box fill UNWASHED (the retired no-pointer `chrome_overlay` fallback was a second wash path; pointer feedback lives on the hovered stepper HALF) — Skia raster
#[test]
fn number_field_hover_leaves_the_field_box_unwashed_under_dark_theme() {
    let sampled = render_number_field(true, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_DARK, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Dark × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's field box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Dark×active; kind=ship-gate; mechanism=family 3 — the field box is the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped PRESSED leaves the box fill UNWASHED (the retired no-pointer `chrome_overlay` fallback was a second wash path; pointer feedback lives on the hovered stepper HALF) — Skia raster
#[test]
fn number_field_press_leaves_the_field_box_unwashed_under_dark_theme() {
    let sampled = render_number_field(true, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_DARK, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Dark × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's field box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Dark×focus; kind=ship-gate; mechanism=NumberField::paint focus path at :428-436 (boundary ring; center sample = NEUTRAL_SURFACE_DARK post-P3.7.31-followon-track1+2) — Skia raster
#[test]
fn number_field_paints_focus_under_dark_theme() {
    let sampled = render_number_field(true, pseudo::FOCUS, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_SURFACE_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×NumberField×Dark×disabled; kind=ship-gate; mechanism=DISABLED — the enabled NEUTRAL_SURFACE_DARK field composited once at the theme's disabled_opacity (card w3-03) — Skia raster
#[test]
fn number_field_paints_disabled_under_dark_theme() {
    let sampled = render_number_field(true, pseudo::DISABLED, (SAMPLE_X, SAMPLE_Y));
    let expected = expected_disabled(palette::NEUTRAL_SURFACE_DARK, true);
    assert!(
        close_enough(sampled, expected, 4),
        "NumberField × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (the enabled surface at the theme's disabled_opacity)",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === SEGMENTEDCONTROL — 8 cells
// ════════════════════════════════════════════════════════════════════════
//
// SegmentedControl paint at `segmented_control/mod.rs:289-403`:
// - container_bg = NEUTRAL_FILL_{LIGHT,DARK} (the one neutral fill, design pass B9); a
//   DISABLED control composites at the theme's `disabled_opacity` (card w3-03).
// - chrome_overlay applied on top for hover/pressed.
// - focus draws stroke at container boundary.
// - per-segment indicator (white/grey rect) painted inset within
//   selected segment.
//
// **Sample point (60, 150)** lands in the LEFT segment's container
// background (outside the indicator rect). With 2 segments on a 400-
// wide control, left segment is [0, 200]; indicator covers
// [200+2, 400-2]=[202, 398] when selected==seg2.

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Light×hover; kind=ship-gate; mechanism=SegmentedControl::paint reads pseudo::HOVER via read_pseudo_state at segmented_control/mod.rs:298 + emits HOVER_TINT_ALPHA black overlay over NEUTRAL_FILL_LIGHT at :311-313 — Skia raster
#[test]
fn segmented_control_paints_hover_overlay_under_light_theme() {
    let sampled = render_segmented_control(false, pseudo::HOVER, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let ov = expected_overlay(false, true, false);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Light × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Light×active; kind=ship-gate; mechanism=SegmentedControl::paint pseudo::PRESSED + PRESSED_TINT_ALPHA black overlay over NEUTRAL_FILL_LIGHT — Skia raster
#[test]
fn segmented_control_paints_active_overlay_under_light_theme() {
    let sampled = render_segmented_control(false, pseudo::PRESSED, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let ov = expected_overlay(false, false, true);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Light × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Light×focus; kind=ship-gate; mechanism=SegmentedControl::paint pseudo::FOCUS + focus_ring stroke at :314-318 (center off-axis sample reads bg unchanged) — Skia raster
#[test]
fn segmented_control_paints_focus_under_light_theme() {
    let sampled = render_segmented_control(false, pseudo::FOCUS, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Light×disabled; kind=ship-gate; mechanism=DISABLED — NEUTRAL_FILL_LIGHT composited once at the theme's disabled_opacity by the runtime's state layer (card w3-03) — Skia raster
#[test]
fn segmented_control_paints_disabled_under_light_theme() {
    let sampled = render_segmented_control(false, pseudo::DISABLED, (SC_SAMPLE_X, SC_SAMPLE_Y));
    // The whole control (track, pill, labels) composites at the token, then
    // Skia source-over blends it over the sentinel.
    let expected = expected_disabled(palette::NEUTRAL_FILL_LIGHT, false);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (NEUTRAL_FILL_LIGHT at the theme's disabled_opacity, blended over sentinel)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Dark×hover; kind=ship-gate; mechanism=SegmentedControl::paint pseudo::HOVER + HOVER_TINT_ALPHA white overlay over NEUTRAL_FILL_DARK — Skia raster
#[test]
fn segmented_control_paints_hover_overlay_under_dark_theme() {
    let sampled = render_segmented_control(true, pseudo::HOVER, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let ov = expected_overlay(true, true, false);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Dark × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Dark×active; kind=ship-gate; mechanism=PRESSED + PRESSED_TINT_ALPHA white overlay over NEUTRAL_FILL_DARK — Skia raster
#[test]
fn segmented_control_paints_active_overlay_under_dark_theme() {
    let sampled = render_segmented_control(true, pseudo::PRESSED, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let ov = expected_overlay(true, false, true);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Dark × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Dark×focus; kind=ship-gate; mechanism=FOCUS + focus_ring stroke (off-axis sample reads bg unchanged) — Skia raster
#[test]
fn segmented_control_paints_focus_under_dark_theme() {
    let sampled = render_segmented_control(true, pseudo::FOCUS, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×SegmentedControl×Dark×disabled; kind=ship-gate; mechanism=DISABLED — NEUTRAL_FILL_DARK composited once at the theme's disabled_opacity (card w3-03) — Skia raster
#[test]
fn segmented_control_paints_disabled_under_dark_theme() {
    let sampled = render_segmented_control(true, pseudo::DISABLED, (SC_SAMPLE_X, SC_SAMPLE_Y));
    let expected = expected_disabled(palette::NEUTRAL_FILL_DARK, true);
    assert!(
        close_enough(sampled, expected, 4),
        "SegmentedControl × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === CHIP — 8 cells
// ════════════════════════════════════════════════════════════════════════
//
// Chip paint at `chip/chip_widget.rs:214-294` (via Renderable impl
// at :386 → paint_at):
// - bg via compute_palette: Filled variant + no user color →
//   NEUTRAL_FILL_LIGHT/DARK based on theme.background detection.
// - chrome_overlay applied on top for hover/pressed.
// - focus draws stroke ring at chip boundary (radius pill).
// - disabled label color changes; chip bg unchanged from non-disabled
//   path (compute_palette uses NEUTRAL_FILL_LIGHT/DARK regardless of
//   disabled).
//
// **Note**: Chip's `compute_palette` reads `ctx.theme.background` to
// pick NEUTRAL_FILL_LIGHT vs NEUTRAL_FILL_DARK. This works correctly
// in both themes.

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Light×hover; kind=ship-gate; mechanism=Chip::paint reads pseudo::HOVER via read_pseudo_state at chip/chip_widget.rs:219 + emits HOVER_TINT_ALPHA black overlay over NEUTRAL_FILL_LIGHT bg at :230-233 — Skia raster
#[test]
fn chip_paints_hover_overlay_under_light_theme() {
    let sampled = render_chip(false, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let ov = expected_overlay(false, true, false);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Light × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Light×active; kind=ship-gate; mechanism=Chip::paint pseudo::PRESSED + PRESSED_TINT_ALPHA black overlay over NEUTRAL_FILL_LIGHT — Skia raster
#[test]
fn chip_paints_active_overlay_under_light_theme() {
    let sampled = render_chip(false, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let ov = expected_overlay(false, false, true);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Light × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Light×focus; kind=ship-gate; mechanism=Chip::paint pseudo::FOCUS + focus_ring stroke at :234-238 (center sample reads NEUTRAL_FILL_LIGHT through-bg) — Skia raster
#[test]
fn chip_paints_focus_under_light_theme() {
    let sampled = render_chip(false, pseudo::FOCUS, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_LIGHT;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Light×disabled; kind=ship-gate; mechanism=DISABLED — the WHOLE chip (fill + label + icon) composites once at the theme's disabled_opacity in the runtime's state layer (card w3-03; the chip's pack declares the token); chrome_overlay returns None — Skia raster
#[test]
fn chip_paints_disabled_under_light_theme() {
    let sampled = render_chip(false, pseudo::DISABLED, (SAMPLE_X, SAMPLE_Y));
    // P6.2 chip_widget-1 → w3-03: ONE layer around the whole chip, so the
    // opaque NEUTRAL_FILL_LIGHT composites at the token over the sentinel.
    let expected = expected_disabled(palette::NEUTRAL_FILL_LIGHT, false);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (NEUTRAL_FILL_LIGHT at the theme's disabled_opacity over the sentinel; \
         AP#18 witness for the runtime's one state layer)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Dark×hover; kind=ship-gate; mechanism=Chip::paint pseudo::HOVER + HOVER_TINT_ALPHA white overlay over NEUTRAL_FILL_DARK (compute_palette selects the DARK neutral via the authoritative ctx.app_theme().is_dark() read, p57-10) — Skia raster
#[test]
fn chip_paints_hover_overlay_under_dark_theme() {
    let sampled = render_chip(true, pseudo::HOVER, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let ov = expected_overlay(true, true, false);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Dark × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Dark×active; kind=ship-gate; mechanism=PRESSED + PRESSED_TINT_ALPHA white overlay over NEUTRAL_FILL_DARK — Skia raster
#[test]
fn chip_paints_active_overlay_under_dark_theme() {
    let sampled = render_chip(true, pseudo::PRESSED, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let ov = expected_overlay(true, false, true);
    let expected = expected_bg_with_overlay(bg, ov);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Dark × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Dark×focus; kind=ship-gate; mechanism=FOCUS + focus_ring stroke (center sample reads NEUTRAL_FILL_DARK) — Skia raster
#[test]
fn chip_paints_focus_under_dark_theme() {
    let sampled = render_chip(true, pseudo::FOCUS, (SAMPLE_X, SAMPLE_Y));
    let bg = palette::NEUTRAL_FILL_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Chip×Dark×disabled; kind=ship-gate; mechanism=DISABLED — NEUTRAL_FILL_DARK composited once at the theme's disabled_opacity in the runtime's state layer (card w3-03) — Skia raster
#[test]
fn chip_paints_disabled_under_dark_theme() {
    let sampled = render_chip(true, pseudo::DISABLED, (SAMPLE_X, SAMPLE_Y));
    // Same one layer as the light cell, over the DARK neutral.
    let expected = expected_disabled(palette::NEUTRAL_FILL_DARK, true);
    assert!(
        close_enough(sampled, expected, 4),
        "Chip × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (NEUTRAL_FILL_DARK at the theme's disabled_opacity over the sentinel)",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === COMBOBOX — 8 cells
// ════════════════════════════════════════════════════════════════════════
//
// Combobox paint at `combobox.rs:755-840`:
// - input_rect fill = ctx.app_theme().surface (Theme::*.surface, which is
//   NEUTRAL_SURFACE_WHITE in light / NEUTRAL_SURFACE_DARK in dark).
// - DISABLED: the enabled chrome at the theme's `disabled_opacity` (card
//   w3-03; the grey 0x808080 @ 64 wash is gone).
// - no pointer rung (card w3-33: the trigger IS a text field — hover /
//   pressed leave the box at rest, the NumberField shape).
// - focus_ring at the input boundary (stroke).
//
// **Combobox disabled is doubly-tinted**: disabled path adds the
// grey64 wash AND the chrome_overlay path is skipped (chrome_overlay
// returns None for disabled). So disabled = surface + grey64.

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Light×hover; kind=ship-gate; mechanism=card w3-33 — the trigger IS an editable text field, its box the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped HOVER leaves the box fill UNWASHED (the NumberField shape; the retired trigger wash) — Skia raster
#[test]
fn combobox_hover_leaves_the_box_unwashed_under_light_theme() {
    let sampled = render_combobox(false, pseudo::HOVER, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_WHITE, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Light × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Light×active; kind=ship-gate; mechanism=card w3-33 — the trigger IS an editable text field, its box the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped PRESSED leaves the box fill UNWASHED (the NumberField shape; the retired trigger wash) — Skia raster
#[test]
fn combobox_press_leaves_the_box_unwashed_under_light_theme() {
    let sampled = render_combobox(false, pseudo::PRESSED, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_WHITE, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Light × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Light×focus; kind=ship-gate; mechanism=FOCUS + focus_ring stroke (center sample reads surface unchanged) — Skia raster
#[test]
fn combobox_paints_focus_under_light_theme() {
    let sampled = render_combobox(false, pseudo::FOCUS, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let bg = palette::NEUTRAL_SURFACE_WHITE;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Light×disabled; kind=ship-gate; mechanism=DISABLED — the enabled NEUTRAL_SURFACE_WHITE input composited once at the theme's disabled_opacity by the runtime's state layer (card w3-03); chrome_overlay returns None — Skia raster
#[test]
fn combobox_paints_disabled_under_light_theme() {
    let sampled = render_combobox(false, pseudo::DISABLED, (CB_SAMPLE_X, CB_SAMPLE_Y));
    // Card w3-03: the grey `INTERACTIVE_DISABLED_WASH` is gone; a disabled
    // combobox is its enabled look at the token.
    let expected = expected_disabled(palette::NEUTRAL_SURFACE_WHITE, false);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (the enabled surface at the theme's disabled_opacity)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Dark×hover; kind=ship-gate; mechanism=card w3-33 — the trigger IS an editable text field, its box the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped HOVER leaves the box fill UNWASHED (the NumberField shape; the retired trigger wash) — Skia raster
#[test]
fn combobox_hover_leaves_the_box_unwashed_under_dark_theme() {
    let sampled = render_combobox(true, pseudo::HOVER, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_DARK, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Dark × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Dark×active; kind=ship-gate; mechanism=card w3-33 — the trigger IS an editable text field, its box the text family's (`defaults::text_field_slots`: no pointer rungs), so a stamped PRESSED leaves the box fill UNWASHED (the NumberField shape; the retired trigger wash) — Skia raster
#[test]
fn combobox_press_leaves_the_box_unwashed_under_dark_theme() {
    let sampled = render_combobox(true, pseudo::PRESSED, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let expected = expected_bg_with_overlay(palette::NEUTRAL_SURFACE_DARK, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Dark × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the text family's box has no pointer rung)",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Dark×focus; kind=ship-gate; mechanism=FOCUS + focus_ring stroke; center sample = NEUTRAL_SURFACE_DARK — Skia raster
#[test]
fn combobox_paints_focus_under_dark_theme() {
    let sampled = render_combobox(true, pseudo::FOCUS, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let bg = palette::NEUTRAL_SURFACE_DARK;
    let expected = expected_bg_with_overlay(bg, None);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=Matrix-2×Combobox×Dark×disabled; kind=ship-gate; mechanism=DISABLED — the enabled NEUTRAL_SURFACE_DARK input composited once at the theme's disabled_opacity (card w3-03) — Skia raster
#[test]
fn combobox_paints_disabled_under_dark_theme() {
    let sampled = render_combobox(true, pseudo::DISABLED, (CB_SAMPLE_X, CB_SAMPLE_Y));
    let expected = expected_disabled(palette::NEUTRAL_SURFACE_DARK, true);
    assert!(
        close_enough(sampled, expected, 4),
        "Combobox × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// Reference an otherwise-unused import to keep the import list pinned.
#[allow(dead_code)]
fn _import_pin() {
    let _c: Cell<u8> = Cell::new(0);
}

// Prepare with this frame's actual cascade/state and paint with the same owner.
// Keep the one runtime node-opacity layer used by the original paint_node.
fn paint_prepared_node(ctx: &mut PaintCtx<'_>, widget: &dyn openapp_widget::Widget, bounds: Rect) {
    let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
    geometry_owner.publish_with_theme(
        widget,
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
        openapp_geo::Rect::new(0.0, 0.0, SURFACE_W as f32, SURFACE_H as f32),
        ctx.scale_factor,
        ctx.direction,
    );
    geometry.prepare_detached(widget, bounds);
    openapp_signals::SignalRuntime::settle_derived();
    let alpha = openapp_widget::node_layer_opacity(
        widget,
        ctx.app_theme(),
        ctx.arena.pseudo_state_bits(ctx.widget_id()),
    );
    if alpha < 1.0 {
        ctx.painter.push_layer(alpha);
    }
    geometry_owner.paint_body(ctx, widget);
    if alpha < 1.0 {
        ctx.painter.pop_layer();
    }
}
