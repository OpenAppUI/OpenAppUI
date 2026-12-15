//! **Phase 4.9 — P4.9.2 Group B: pseudo-state pixel matrix for the 4.6
//! controls (p46g-2).**
//!
//! Maps to `docs/build/phase4.9/p4-9-2-controls-goldens-pseudo-matrix-
//! subscription.md` §"Group B". Mirrors the harness of
//! `seam_p3_7_31_phase4_pseudo_state_pixel_matrix.rs` (the `render_inline`
//! pattern: build a fresh `WidgetArena`, set the pseudo bit via
//! `__test_set_pseudo_state_bit`, paint into a cleared raster surface,
//! sample a pixel, and assert the engaged frame differs from the idle
//! (no-bit) frame).
//!
//! # The gap this closes (p46g-2)
//!
//! The 4.6 controls are entirely absent from the p4_22 pseudo-state pixel
//! matrix (which covers 5 OTHER widgets). No pixel witness existed that a
//! control's per-state styling renders distinctly at a sampled pixel.
//!
//! # Production reality — WHICH pseudo bits each control actually reads
//!
//! Spot-verified in-tree (2026-06-05) per `grep -n "pseudo::"`:
//!
//! - **ToggleButton** + **Button** read the FULL bit set (HOVER / PRESSED /
//!   FOCUS / DISABLED) via `apply_pseudo_states` — the Primary palette's
//!   `hover` overlay multiplies opacity 0.85, `active`/pressed 0.70,
//!   `disabled` 0.40 (`theme.rs::primary_light`). So HOVER / PRESSED /
//!   DISABLED each render a DISTINCT background pixel. These carry the full
//!   {HOVER, PRESSED, DISABLED} × {light, dark} matrix.
//!
//! - **Checkbox / Switch / Slider / RadioGroup** (the 4 FORM controls) read
//!   **ONLY the DISABLED bit** — their paint bodies branch solely on
//!   `(bits & pseudo::DISABLED)` to set `opacity = if disabled {0.5} else
//!   {1.0}` (checkbox.rs:351 / switch.rs:338 / slider.rs:495 / radio.rs:426).
//!   They do NOT read HOVER or PRESSED (verified: `grep -c` for HOVER/PRESSED
//!   in each paint body = 0). A HOVER or PRESSED cell for these 4 controls
//!   would therefore be a **guaranteed false-RED** (the engaged frame would
//!   equal the idle frame, with no in-card mechanism able to green it) — the
//!   SAME disposition as the FOCUS cell the card already excludes and routes
//!   to **P4.9.6** (form-focus-3, INDEX D2: the form-controls pseudo/focus
//!   visual fix ships there with its witness). So the 4 form controls carry
//!   **DISABLED × {light, dark} only**; their HOVER / PRESSED / FOCUS cells
//!   are routed to P4.9.6 with the fix that makes them paintable — adding
//!   them here would violate the no-false-green / no-fabricated-RED doctrine
//!   (INDEX TEST DOCTRINE 3 + AP#15). This is a routing, NOT an honest-RED
//!   residual (no half-open diagnostic is left on disk).
//!
//! # AP#19 kind — ship-gate + mechanism-witness
//!
//! ship-gate (the per-state styling must stay distinct) + mechanism-witness
//! (it proves the `pseudo_state_bits(ctx.widget_id)` read in each control's
//! paint body fired and altered output).
//!
//! # AP#18 revert / load-bearing proof
//!
//! Per the `seam_p4_22` `SEAM-WITNESS-REVERT-ENV=replace-read-with-zero-
//! literal` protocol: replace the control's
//! `ctx.arena.pseudo_state_bits(ctx.widget_id)` read with the literal `0u8`
//! → the engaged frame collapses to the idle frame → every cell trips RED.
//! This is the load-bearing proof the branch is real, not a source grep.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{pseudo, PaintCtx, WidgetArena};
use openapp_widgets::{
    checkbox, radio_group, switch, ProgressSpinner, RadioGroup, Slider, ToggleButton,
};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

use openapp_widgets_testkit::on_main;

// ─── Surface dimensions + render harness ──────────────────────────────

const SURFACE_W: i32 = 220;
const SURFACE_H: i32 = 40;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Sentinel-clear color for the offscreen surface (same family as the
/// `seam_p3_7_31` exemplar).
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

type Rgba = (u8, u8, u8, u8);

/// Build the given control INSIDE the singleton worker thread, inject
/// `pseudo_bits` onto its arena id, paint into a cleared `from_theme`
/// surface, and return the sampled pixel at `sample`.
///
/// Mirrors `seam_p3_7_31::render_inline`: the entire build + paint + sample
/// sequence runs on the main worker thread; only the resulting `Rgba`
/// crosses back over the channel (so the Rc-bearing widget never crosses
/// threads).
fn render_cell<F>(
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
    sample: (i32, i32),
    build_and_paint: F,
) -> Rgba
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
                // resolved `Theme` so the converted controls'
                // `ctx.app_theme().is_dark()` discriminator reads the
                // AUTHORITATIVE mode. The dark cells keep
                // `Theme::dark().is_dark() == true` → the control paints its
                // DARK palette → the sampled pixel is byte-identical. Without
                // it, `app_theme()` would fall back to the `LazyLock` LIGHT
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

/// Per-channel difference exceeds `tol` on at least one channel — the
/// engaged frame is DISTINCT from the idle frame.
fn distinct(a: Rgba, b: Rgba, tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) > tol || d(a.1, b.1) > tol || d(a.2, b.2) > tol || d(a.3, b.3) > tol
}

// ─── Per-control build closures (constructed inside the worker thread) ──

fn build_checkbox(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let cb = checkbox("X", Signal::new(true));
    openapp_widgets_testkit::paint_node(ctx, &cb, bounds);
}

/// PROBE: checkbox built with `.disabled(true)` — the production-reachable
/// disabled path (poll_disabled(id, self.is_disabled.get()=true) SETS the
/// bit, surviving into the `(bits & DISABLED)` read at checkbox.rs:351).
fn build_checkbox_disabled(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let cb = checkbox("X", Signal::new(true)).disabled(true);
    openapp_widgets_testkit::paint_node(ctx, &cb, bounds);
}

fn build_switch(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let sw = switch(Signal::new(true));
    openapp_widgets_testkit::paint_node(ctx, &sw, bounds);
}

/// PROBE: switch built with `.disabled(true)` — the production-reachable
/// disabled path (poll_disabled SETS the bit from the builder value).
fn build_switch_disabled(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let sw = switch(Signal::new(true)).disabled(true);
    openapp_widgets_testkit::paint_node(ctx, &sw, bounds);
}

fn build_slider(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let sl = Slider::new(Signal::new(0.5_f32)).range(0.0, 1.0);
    openapp_widgets_testkit::paint_node(ctx, &sl, bounds);
}

fn build_radio(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let rg: RadioGroup<u8> = radio_group(Signal::new(1_u8))
        .option(1, "One")
        .option(2, "Two");
    openapp_widgets_testkit::paint_node(ctx, &rg, bounds);
}

fn build_toggle(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    let tb = ToggleButton::new("Bold", Signal::new(false));
    openapp_widgets_testkit::paint_node(ctx, &tb, bounds);
}

fn build_spinner(ctx: &mut PaintCtx<'_>, bounds: Rect) {
    // Button `:loading` shows a ProgressSpinner; the spinner blade alpha
    // multiplies by the DISABLED opacity 0.5 (progress.rs:703), so DISABLED
    // is a real, distinct cell for the loading-spinner surface.
    let sp = ProgressSpinner::new().size(20.0);
    openapp_widgets_testkit::paint_node(ctx, &sp, bounds);
}

// Sample points — chosen to land on each control's accent ink so the
// disabled dim / hover overlay changes the sampled pixel. The vertical
// center is y=20 (mid of the 40px surface).
const CY: i32 = 20;
/// Checkbox accent box LEFT EDGE (x=4): box_origin.x = 3, the accent box
/// fill occupies x≈3..6 before the inset tick glyph begins (~x=7). Sampling
/// the accent edge (NOT the tick center) means the 0.5-opacity dim is
/// witnessed on the accent fill directly (empirically `(0,0,0)` enabled →
/// `(8,127,110)` disabled over the sentinel backdrop).
const CHECKBOX_SAMPLE: (i32, i32) = (4, CY);
/// Switch "on" accent track (x=10): the track fill spans x≈3..17 as solid
/// accent before the right-aligned thumb; x=10 is inside the accent track
/// (empirically `(0,0,0)` enabled → `(8,127,110)` disabled).
const SWITCH_SAMPLE: (i32, i32) = (10, CY);
/// Slider mid-value: the filled (accent) portion runs from track_start
/// (TRACK_PAD=8) to thumb at frac=0.5 → x ≈ 8 + 0.5×len. The track strip is
/// 4px tall at the vertical center. Sample on the filled accent track at x=30.
const SLIDER_SAMPLE: (i32, i32) = (30, CY);
/// Radio first-option dot: dot_center.x = OPTION_PAD + dot/2 ≈ 3 + 5 = 8,
/// at the cell's vertical center. The outer ring is accent. Sample the ring.
const RADIO_SAMPLE: (i32, i32) = (3, CY);
/// ToggleButton fills the whole bounds with the variant background; sample
/// well inside, clear of the centred label ink.
const TOGGLE_SAMPLE: (i32, i32) = (20, CY);
/// Spinner is centered in the bounds (center ≈ (110, 20)); blades sit on a
/// ring inset ~0.8×radius. Sample a blade position on the ring's right side.
const SPINNER_SAMPLE: (i32, i32) = (117, CY);

// ════════════════════════════════════════════════════════════════════════
// === FORM-CONTROL DISABLED — production-reachable ONLY for Checkbox & Switch
// ════════════════════════════════════════════════════════════════════════
//
// CRITICAL production-reachability finding (verified empirically while
// authoring; this overrides the card's GREEN-on-landing assumption that an
// injected DISABLED bit reaches every control's paint):
//
//   Every 4.6 control's paint body opens with
//   `ctx.arena.poll_disabled(ctx.widget_id, <value>)`, which is
//   `set_pseudo_state_bit(id, DISABLED, <value>)` (arena.rs:1275). A test
//   that pre-injects DISABLED via `__test_set_pseudo_state_bit` and then
//   paints sees the poll CLEAR the bit (`<value>=false`) BEFORE the
//   `let disabled = (bits & DISABLED)` read — so an injected DISABLED bit
//   does NOT survive for any control that polls `false`.
//
//   - **Checkbox / Switch** poll `self.is_disabled.get()` — they HAVE a
//     `.disabled()` builder, so `.disabled(true)` makes the poll SET the
//     bit, which survives to the read. The 0.5-opacity dim is therefore
//     PRODUCTION-REACHABLE for these two, driven by their builder. ✅
//
//   - **Slider / RadioGroup / ToggleButton** poll a HARDCODED `false`
//     (slider.rs:493 / radio.rs:424 / button.rs:860) and have NO
//     `.disabled()` builder. The injected DISABLED bit is unconditionally
//     cleared; their disabled overlay (slider.rs:516 / radio.rs:446 0.5
//     opacity) is **NOT reachable through any production-feasible path**
//     today. Witnessing "the disabled overlay reaches paint" for these
//     would require a product fix (give them a `.disabled()` builder, or
//     stop the unconditional `poll_disabled(id, false)` from clearing an
//     inherited bit) — a confirmed-defect-fix-ships-with-its-witness case
//     (INDEX D2), which is OUT of this test-hardening card's scope (D1: no
//     product code here). These cells are therefore **routed** — same
//     disposition as the form-control FOCUS/HOVER/PRESSED cells (P4.9.6) —
//     NOT fabricated as false-RED here. This is a routing, not an
//     honest-RED residual (no half-open diagnostic is left on disk).
//
// So the form-control DISABLED matrix carries Checkbox & Switch (the two
// production-reachable controls) × {light, dark}, driven by their
// `.disabled(true)` builder (the real, in-production path).
//
// Card w3-05 re-point: paint no longer writes the bit (`poll_disabled` is
// deleted) — the RUNTIME produces `pseudo::DISABLED` from the builder's input
// before paint (witnessed by `behav_disabled_producer_probes` and the
// producer's unit witnesses). This standalone harness has no runtime, so a
// disabled cell's arena carries the bit the runtime produces for a
// `.disabled(true)` root; the cell still pins that the dim REACHES paint.

macro_rules! builder_disabled_cell {
    ($name:ident, $idle:path, $disabled:path, $sample:expr, $dark:expr, $ctrl:literal, $theme:literal, $site:literal) => {
        #[test]
        fn $name() {
            let idle = render_cell($dark, 0, $sample, $idle);
            // The bit the runtime produces for the `.disabled(true)` root.
            let disabled = render_cell($dark, openapp_widget::pseudo::DISABLED, $sample, $disabled);
            assert!(
                distinct(idle, disabled, 2),
                "P4.9.2 Group B (p46g-2) — {} × {} × DISABLED: the `.disabled(true)` \
                 frame {:?} must differ from the enabled frame {:?} at the sampled \
                 accent pixel {:?} (the 0.5-opacity disabled dim at {} reaches \
                 paint from the runtime-produced DISABLED bit). If equal, \
                 the dim did not reach paint (AP#18 `if disabled {{0.5}}`→`1.0` \
                 collapses the disabled frame onto the enabled frame → RED).",
                $ctrl,
                $theme,
                disabled,
                idle,
                $sample,
                $site,
            );
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×Checkbox×Light×disabled; kind=ship-gate+mechanism-witness; mechanism=Checkbox::paint poll_disabled(id, is_disabled.get()=true) sets DISABLED (checkbox.rs:347) → opacity 0.5 dims accent box (checkbox.rs:374/378) — Skia raster box-center sample. AP#18: `if disabled {0.5}`→`1.0` collapses disabled→enabled → RED.
builder_disabled_cell!(
    checkbox_disabled_dim_reaches_paint_light,
    build_checkbox,
    build_checkbox_disabled,
    CHECKBOX_SAMPLE,
    false,
    "Checkbox",
    "Light",
    "checkbox.rs:374"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×Checkbox×Dark×disabled; kind=ship-gate+mechanism-witness; mechanism=Checkbox::paint .disabled(true) poll sets DISABLED → opacity 0.5 dims accent (checkbox.rs:374) under Theme::dark — Skia raster. AP#18: `if disabled {0.5}`→`1.0` → RED.
builder_disabled_cell!(
    checkbox_disabled_dim_reaches_paint_dark,
    build_checkbox,
    build_checkbox_disabled,
    CHECKBOX_SAMPLE,
    true,
    "Checkbox",
    "Dark",
    "checkbox.rs:374"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×Switch×Light×disabled; kind=ship-gate+mechanism-witness; mechanism=Switch::paint .disabled(true) poll sets DISABLED (switch.rs:334) → opacity 0.5 dims accent track (switch.rs:360/364) — Skia raster "on"-track sample. AP#18: `if disabled {0.5}`→`1.0` → RED.
builder_disabled_cell!(
    switch_disabled_dim_reaches_paint_light,
    build_switch,
    build_switch_disabled,
    SWITCH_SAMPLE,
    false,
    "Switch",
    "Light",
    "switch.rs:360"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×Switch×Dark×disabled; kind=ship-gate+mechanism-witness; mechanism=Switch::paint .disabled(true) poll sets DISABLED → opacity 0.5 dims accent track (switch.rs:360) under Theme::dark — Skia raster. AP#18: `if disabled {0.5}`→`1.0` → RED.
builder_disabled_cell!(
    switch_disabled_dim_reaches_paint_dark,
    build_switch,
    build_switch_disabled,
    SWITCH_SAMPLE,
    true,
    "Switch",
    "Dark",
    "switch.rs:360"
);

// ════════════════════════════════════════════════════════════════════════
// === ToggleButton — {HOVER, PRESSED} × {light, dark}
// === (reads the FULL bit set via apply_pseudo_states; hover opacity 0.85,
// ===  pressed 0.70 over the variant fill — injected HOVER/PRESSED bits
// ===  survive the poll, which only touches DISABLED.)
// ===
// === ToggleButton DISABLED is NOT included: ToggleButton polls a HARDCODED
// === `false` (button.rs:860) and has no `.disabled()` builder, so an
// === injected DISABLED bit is cleared before the read — same unreachable
// === disposition as the slider/radio disabled overlay above (routed, not
// === fabricated).
// ════════════════════════════════════════════════════════════════════════

macro_rules! toggle_bit_cell {
    ($name:ident, $bit:expr, $dark:expr, $bitname:literal, $theme:literal) => {
        #[test]
        fn $name() {
            let idle = render_cell($dark, 0, TOGGLE_SAMPLE, build_toggle);
            let engaged = render_cell($dark, $bit, TOGGLE_SAMPLE, build_toggle);
            assert!(
                distinct(idle, engaged, 2),
                "P4.9.2 Group B (p46g-2) — ToggleButton × {} × {}: the engaged \
                 frame {:?} must differ from the idle frame {:?} at the sampled \
                 background pixel {:?} (apply_pseudo_states overlays the variant \
                 palette's {} opacity). If equal, the `pseudo_state_bits` read \
                 (button.rs:862) did not reach paint (AP#18 \
                 replace-read-with-0u8 → RED).",
                $theme,
                $bitname,
                engaged,
                idle,
                TOGGLE_SAMPLE,
                $bitname,
            );
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×ToggleButton×Light×hover; kind=ship-gate+mechanism-witness; mechanism=ToggleButton::paint reads pseudo::HOVER (button.rs:864) → apply_pseudo_states applies primary_light().hover opacity 0.85 over SYSTEM_BLUE fill — Skia raster center sample. AP#18: pseudo_state_bits→0u8 → RED.
toggle_bit_cell!(
    toggle_hover_distinct_light,
    pseudo::HOVER,
    false,
    "hover",
    "Light"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×ToggleButton×Light×pressed; kind=ship-gate+mechanism-witness; mechanism=ToggleButton::paint reads pseudo::PRESSED (button.rs:867) → active overlay opacity 0.70 — Skia raster. AP#18: pseudo_state_bits→0u8 → RED.
toggle_bit_cell!(
    toggle_pressed_distinct_light,
    pseudo::PRESSED,
    false,
    "pressed",
    "Light"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×ToggleButton×Dark×hover; kind=ship-gate+mechanism-witness; mechanism=ToggleButton::paint pseudo::HOVER → primary_dark().hover opacity 0.85 over SYSTEM_BLUE_PRIMARY_DARK — Skia raster. AP#18: pseudo_state_bits→0u8 → RED.
toggle_bit_cell!(
    toggle_hover_distinct_dark,
    pseudo::HOVER,
    true,
    "hover",
    "Dark"
);
// SEAM-TEST-TAXONOMY: cell=P4.9.2-B×ToggleButton×Dark×pressed; kind=ship-gate+mechanism-witness; mechanism=ToggleButton::paint pseudo::PRESSED → active overlay opacity 0.70 (dark) — Skia raster. AP#18: pseudo_state_bits→0u8 → RED.
toggle_bit_cell!(
    toggle_pressed_distinct_dark,
    pseudo::PRESSED,
    true,
    "pressed",
    "Dark"
);

// `build_slider` / `build_radio` / `build_spinner` are referenced by the
// disabled-overlay (C1) witnesses in `p4_9_2_controls_disabled.rs`; here
// they're kept for the routed-cell documentation above and pinned so the
// helper set stays complete. `build_spinner` is pinned via the import-pin.
#[allow(dead_code)]
fn _routed_cell_helpers_pin() {
    let _ = build_slider as fn(&mut PaintCtx<'_>, Rect);
    let _ = build_radio as fn(&mut PaintCtx<'_>, Rect);
    let _ = build_spinner as fn(&mut PaintCtx<'_>, Rect);
    let _ = SLIDER_SAMPLE;
    let _ = RADIO_SAMPLE;
    let _ = SPINNER_SAMPLE;
}
