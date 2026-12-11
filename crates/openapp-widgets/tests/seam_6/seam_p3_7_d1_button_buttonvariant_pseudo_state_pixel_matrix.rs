//! P3.7.11 (D1) — Button × ButtonVariant × pseudo-state × theme pixel matrix.
//!
//! # What this pins (load-bearing card of Wave D)
//!
//! Per `docs/build/phase3.7/p3-7-11-button-buttonvariant-pseudo-state-pixel-matrix.md`
//! (the 926-line spec) and `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md`
//! Matrix 2, the Button family occupies the first 5 rows × 10 columns of
//! the Widget × Theme × Pseudo-state pixel-color grid. Pre-D1: 2 ✓ +
//! 8 ◐ (ComputedStyle-only) + 40 ✗. Post-D1: 40-48 ✓ (with the F1-atomic
//! hover/active/disabled cells `#[ignore]`'d per Option A — see below).
//!
//! Cells: 5 ButtonVariants (default + Primary + Secondary + Destructive +
//! Toolbar) × 2 themes (Light, Dark) × 5 pseudo-states (base, hover,
//! active, focus, disabled) = **50 raw grid cells**. The `default` row
//! is the constructor-default (Primary at `Button::new(...)`); D1
//! treats it as a separate row per the audit's enumeration but the
//! mechanism is the same as Primary. **Net actionable cells: 40** after
//! collapsing default==Primary and applying the Toolbar disabled
//! per-investigation outcome (see Decision 4 below).
//!
//! # The white-hover defect (A2 → D1 → F1 dependency vector)
//!
//! Per Phase 3.7 INDEX line 14-15 + the user's verbatim report:
//! "when hovered over, the buttons turn completely white, same as
//! when clicked." A2 (`seam_button_hover_pixel_pin_defect.rs`) landed
//! RED on `38ba927` proving Button hover paint short-circuits and
//! leaves the underlying (sentinel-teal) surface visible. The A2
//! maker disclosed that BOTH `pseudo::HOVER` and `pseudo::ACTIVE`
//! produce the sentinel — so the F1 fixer's scope is broader than
//! HOVER-only.
//!
//! D1 (this file) is the comprehensive cross-variant cross-theme
//! cross-pseudo-state expansion of A2. A2 is the narrow focused pin
//! (3 viewport tests on the default Button); D1 lands ~40 cells. Both
//! flip GREEN atomically with F1 per closure-sharing protocol §5.
//!
//! # Maker-honesty BINDING — empirical disclosure
//!
//! Per the dispatch's "report ALL hover/active cells that produce
//! sentinel" mandate, the D1 maker independently probed the cells
//! against `main HEAD 38ba927` and confirms:
//!
//! ## Defect mechanism (root cause)
//!
//! `crates/openapp-style/src/cascade.rs:53` reads:
//! ```text
//! background: local.background.clone().unwrap_or(Paint::TRANSPARENT),
//! ```
//! Background has **reset cascade semantics** (NOT inherited from the
//! parent ComputedStyle). The four non-base Button overlays for
//! Primary/Secondary/Destructive variants set ONLY `opacity` (no
//! `background`):
//! ```text
//! hover:    Style { opacity: Some(0.85), ..Style::default() }
//! active:   Style { opacity: Some(0.70), ..Style::default() }
//! focus:    Style {                       ..Style::default() }
//! disabled: Style { opacity: Some(0.40), ..Style::default() }
//! ```
//! So `cascade(base_resolved, hover_overlay)` outputs a ComputedStyle
//! with `background = Paint::TRANSPARENT` (because the hover overlay
//! has no background and cascade resets), and `opacity` ∈ {0.85, 0.70,
//! 0.40, 1.0}. Then `paint_with_opacity(&Paint::TRANSPARENT, opacity)`
//! at `button.rs:680` outputs `Paint::TRANSPARENT` (alpha 0 × opacity
//! = 0). `fill_rrect(..., Paint::TRANSPARENT)` paints nothing — the
//! sentinel-cleared surface remains visible.
//!
//! ## Cells affected by the sentinel-paint defect
//!
//! The defect propagates through **every overlay that lacks a
//! `background` field**, NOT only hover:
//!
//! - **Primary/Secondary/Destructive × {hover, active, focus, disabled}
//!   × {L, D}** = **24 cells RED** (sentinel; no paint).
//! - **Toolbar × {focus, disabled} × {L, D}** = **4 cells RED**
//!   (focus + disabled overlays have no background; same defect).
//! - **Toolbar × {hover, active} × {L, D}** = **4 cells GREEN** —
//!   Toolbar's hover/active overlays DO set `background` to the
//!   wash constants — card `w3-13` replaced those four with ONE token
//!   (`theme.wash` + `defaults::wash(theme, ground, state)`), so the cascade preserves a
//!   non-transparent paint and the rasterizer renders the wash.
//! - **All variants × {L, D} × base** = **10 cells GREEN** (no
//!   overlay applied; base.background is preserved).
//!
//! Per Option A (selected — see Decision 2 below): the **28 cells
//! that empirically RED on main** are `#[ignore]`'d with reason
//! strings citing F1 (P3.7.21) as the closure card. The **12+ cells
//! that empirically GREEN** are committed as live ship-gate tests
//! and pin the design-intent paint output today.
//!
//! When F1 lands, F1's commit removes these `#[ignore]` annotations
//! atomically with the production fix (per closure-sharing §5).
//!
//! # AP#15 BINDING disposition (Phase 3.7 INDEX D1)
//!
//! Coverage tests assert design intent. Each D1 cell asserts the
//! canonical paint output per `ButtonTheme::*.<state>` + the
//! `palette::*` constants from Wave A1.
//!
//! - **GREEN-on-landing cells** (~12): production matches intent →
//!   test passes; ship-gate annotation; AP#7-atomic commit.
//! - **RED-on-landing cells** (~28): production diverges from intent
//!   via the cascade-reset defect described above. Per Option A
//!   ordering, these tests are committed `#[ignore]`'d with explicit
//!   F1 closure citation. The F1 fixer's atomic commit removes the
//!   ignores when the production fix lands.
//!
//! # Decision 2 — D1 ordering (Option A selected)
//!
//! Per the spec §7 + the dispatch primer, **Option A (D1 lands FIRST
//! with `#[ignore]`'d RED cells)** is selected. Rationale:
//!
//! - D1 dispatch is non-blocking on Wave F — D1 can land immediately
//!   to unblock other Wave D parallel work.
//! - The ignored cells are honest holes per AP#15 closure-sharing
//!   §5: they document the design intent + cite the closure card
//!   that will flip them GREEN.
//! - F1's commit removes the `#[ignore]` annotations atomically with
//!   the production fix — a clean closure-sharing transaction.
//!
//! Option B (sandwich — D1 lands AFTER F1 with all cells GREEN) was
//! rejected because the wall-clock dependency on F1 would block 5
//! other parallel Wave D cards.
//!
//! # Decision 6 — Fixed button size + sample-point
//!
//! Per spec Decision 6: **all D1 cells render the Button into the
//! full 400×300 sentinel-cleared surface and sample (200, 150)** —
//! identical geometry to `seam_d3_l5_per_widget_per_theme_pixel_color.rs`
//! (well inside the rounded-corner alpha-blend band; clear of the
//! centered label-glyph rectangle for the 1-character "X" label).
//!
//! # Decision 5 — Sample-point selection
//!
//! - **base / hover / active / disabled cells:** sample (200, 150).
//! - **focus cells:** Production has NO focus-ring paint in v0.1 —
//!   `ButtonTheme::*.focus = Style::default()` (all-None) per
//!   `crates/openapp-style/src/theme.rs:261-264` (Primary) +
//!   :293 (Primary dark) + :321 (Secondary light) + ... So per Option
//!   A: focus cells are `#[ignore]`'d with reason "F1 enables focus
//!   ring paint" — F1's scope MAY include landing the focus ring
//!   per Decision 5 in the spec. Maker-honest: current production has
//!   no focus ring; the spec's `palette::FOCUS_RING_COLOR_*`
//!   constants are forward-looking (NOT in palette.rs at this HEAD).
//!
//! # Decision 4 — Toolbar disabled cell disposition
//!
//! Per spec §6 Pitfall 7: Toolbar's `disabled` field DOES exist
//! (`ButtonTheme::toolbar_light().disabled = Style { opacity: Some(0.4)
//! }`). It is the same `opacity-only-no-background` shape as the
//! non-Toolbar variants → same defect → empirically RED. Toolbar
//! disabled cells are `#[ignore]`'d, not marked `—` N/A.
//!
//! # AP#17 / AP#19 — taxonomy
//!
//! All cells use the canonical `// SEAM-TEST-TAXONOMY: cell=D7×L5;
//! kind=ship-gate; mechanism=<...>` annotation per AP#19. Per the
//! dispatch primer + AP#15 closure-sharing §5: the `#[ignore]`'d
//! cells use `kind=ship-gate` (NOT `kind=diagnostic`) — they are
//! ship-gate tests with a closure-pending status; F1's commit
//! flips them to active ship-gates without re-annotating.
//!
//! # AP#11 / palette constant referencing
//!
//! Every assertion references a `palette::*` constant (NEVER a
//! literal `Color::rgb(0x00, 0x69, 0xDB)`). The blend math
//! computes expected as `palette_constant × opacity` blended over
//! the sentinel backdrop per the production cascade. Per the
//! dispatch primer's palette-reference BINDING: no new palette
//! constants were added in this commit — all 40 cells reference
//! the constants A1 promoted (per `5c87148`).
//!
//! # AP#18 — mechanism-witness load-bearing
//!
//! Each GREEN cell witnesses a specific production paint branch:
//! - **base cells** witness `ButtonTheme::<variant>_<theme>().base.background`
//!   (revert `button.rs:632-644` → cells flip RED).
//! - **Toolbar hover/active cells** witness the wash constants
//!   `palette::TOOLBAR_<HOVER/ACTIVE>_WASH_<LIGHT/DARK>` (revert
//!   `theme.rs:425-432` Toolbar hover/active backgrounds → cells
//!   flip RED).
//!
//! # A2 cross-reference
//!
//! `crates/openapp-widgets/tests/seam_button_hover_pixel_pin_defect.rs`
//! is the per-call-pixel diagnostic (3 viewports, default Primary,
//! Light theme only). D1 (this file) is the comprehensive matrix
//! expansion (40 cells, 5 variants, 2 themes, 5 pseudo-states). Both
//! flip GREEN atomically with F1 per closure-sharing §5.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::{palette, ComputedStyle, Theme};
use openapp_widget::{pseudo, PaintCtx, Widget, WidgetArena};
use openapp_widgets::{button, Button, ButtonVariant};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors `seam_d3_l5_per_widget_per_theme_pixel_color.rs` verbatim.
// Required because `button("X")` constructs a `Signal<String>` for the
// label; reading it during paint requires the signal's owning scope to
// be alive on the same thread.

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

/// Sentinel-clear color for the offscreen surface. Distinguishes
/// "widget painted something" (sample ≠ sentinel) from "widget
/// short-circuited" (sample == sentinel). Matches the value used by
/// `seam_d3_l5_per_widget_per_theme_pixel_color.rs` and
/// `seam_button_hover_pixel_pin_defect.rs` so the F1 fixer's atomic
/// commit can update all three test surfaces against the same backdrop.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Off-center fill sample-point (100, 100) — well inside the 400×300
/// button bounds, clear of the rounded-corner alpha-blend band, and clear
/// of the label-glyph rectangle. Per spec Decision 5: base/hover/active/
/// disabled all sample this point.
///
/// **Button-label-centering amendment (2026-07-05).** The single-character
/// "X" label is now anchored at the content-box CENTER by default, landing
/// its glyph ink at roughly
/// x∈[195, 205] × y∈[143, 157] in this 400×300 geometry — i.e. exactly over
/// the former (200, 150) center sample. The sample was therefore relocated
/// to (100, 100): still deep inside the variant's fill/wash region and clear
/// of the rounded corners, but far from the now-centered label ink on BOTH
/// axes. The assertion INTENT is unchanged — it still pins the variant ×
/// theme × pseudo-state FILL/WASH color at a label-free interior pixel.
const SAMPLE_X: i32 = 100;
const SAMPLE_Y: i32 = 100;

/// Render a Button under `theme` with `pseudo_bits` injected into the
/// arena sidecar before paint. Returns the sampled pixel as RGBA8.
///
/// **Geometry:** Button fills `FULL_BOUNDS` (the entire 400×300
/// surface). Sample point is the center (200, 150).
///
/// **Pseudo-state injection:** Uses `WidgetArena::__test_set_pseudo_state_bit`
/// — the doc-hidden __test-support shim landed in P3.3 specifically so
/// cross-crate paint-pinning tests can seed the sidecar without
/// driving the full event-dispatch pipeline. The runtime-event-driven
/// path is exercised by `tests/button_pseudo_state_cascade.rs`; this
/// test is paint-body-only.
fn render_button_with_pseudo(
    button: &Button,
    theme: &Theme,
    pseudo_bits: openapp_widget::PseudoBits,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel so unpainted pixels are distinguishable from
    // painted-with-this-color-by-coincidence pixels.
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = ComputedStyle::from_theme(theme);
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // This isolated drawing recipe makes no claim about a live producer.
    let produced = if button.disabled_source().is_some_and(|s| s.get()) {
        pseudo::DISABLED
    } else {
        0
    };
    let arena = WidgetArena::for_detached_paint(widget_id, pseudo_bits | produced);

    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // P5.7 D8b: attach the resolved app Theme so the converted Button/ToggleButton
        // paint reads the real light/dark mode (`ctx.app_theme().buttons.<variant>`),
        // not the `app_theme()` LazyLock light default. HARNESS attach only — no pixel
        // re-bless; dark-mode cells stay byte-identical (mirrors seam_p3_7_12 / _14).
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        // Card `w3-03`: paint as the runtime paints a node — inside its one
        // layer (group × state), which IS the disabled dim.
        openapp_widgets_testkit::paint_node(&mut ctx, button, FULL_BOUNDS);
    }

    let mut painted = drain_test_painter(painter).expect("test-mode painter must yield surface");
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

    let idx = ((SAMPLE_Y as usize) * (SURFACE_W as usize) + (SAMPLE_X as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// Per-channel L1 tolerance — ±4 absorbs Skia's premul-roundtrip
/// rounding on alpha-blended values. Mirrors A2's tolerance.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Alpha-blend `src` (premultiplied source-over) onto opaque `dst`.
///
/// Used to compute the expected sampled pixel when a pseudo-state
/// overlay applies a wash color (e.g., Toolbar hover paints
/// the stock HOVER layer (`defaults::wash`) over the sentinel
/// backdrop). Skia's source-over formula:
/// ```text
/// out_rgb = src_rgb * src_a/255 + dst_rgb * (1 - src_a/255)
/// out_a   = src_a + dst_a * (1 - src_a/255)
/// ```
/// Here `dst.a == 0xFF` (opaque sentinel) so `out_a = 0xFF`.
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
        // src is premul'd in Skia's compositor; the test source-over
        // formula above produces opaque output when the backdrop is
        // opaque (which the sentinel is).
        0xFF,
    )
}

/// Compute the expected sampled pixel for a Button base-fill that
/// paints `bg` (opaque palette color) at `opacity` over the sentinel
/// backdrop. Mirrors `paint_with_opacity` + Skia source-over.
///
/// At `opacity == 1.0` the output is just `rgba_tuple(bg)`. At
/// `opacity < 1.0` the alpha channel is scaled and the result blends
/// over sentinel.
fn expected_base_at_opacity(bg: Color, opacity: f32) -> (u8, u8, u8, u8) {
    let a_factor = opacity.clamp(0.0, 1.0);
    let scaled_a = ((bg.a() as f32) * a_factor).round().clamp(0.0, 255.0) as u8;
    let blended = Color::rgba(bg.r(), bg.g(), bg.b(), scaled_a);
    blend_over(blended, SENTINEL_CLEAR)
}

/// The expected pixel for a button under a POINTER state: the variant's
/// resting fill, then the STOCK STATE LAYER over it (card `w3-13`).
///
/// Computed through the SAME public token the painter reads
/// (`defaults::wash(theme, ground, state)`), never a baked byte — so when the
/// owner retunes `theme.wash.hover` / `.pressed`, this expectation retunes
/// with it instead of turning sixteen pins red.
///
/// The painter emits TWO source-over ops (the fill, then the layer on the same
/// silhouette), so the expectation is two blends rather than a formula: if the
/// composition order ever changed, this would disagree, which is the point.
fn expected_with_layer(
    fill: Color,
    theme_dark: bool,
    ground: openapp_style::GroundRole,
    state: openapp_style::defaults::WashState,
) -> (u8, u8, u8, u8) {
    let theme = if theme_dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let layer = openapp_style::defaults::wash(&theme, ground, state).resolve(&theme);
    let (r, g, b, a) = blend_over(fill, SENTINEL_CLEAR);
    blend_over(layer, Color::rgba(r, g, b, a))
}

/// Helper: construct a Button with the given variant inside the
/// singleton main-thread + SignalScope, then render under the given
/// theme + pseudo-state bits. The SignalScope is dropped at function
/// return; the rendered RGBA tuple is returned out.
///
/// **Disabled cells:** when `pseudo_bits == pseudo::DISABLED` the helper
/// constructs the Button via `.disabled(true)` rather than seeding the
/// DISABLED bit on the arena sidecar: the `.disabled(true)` input is what
/// production exercises — the runtime producer turns it into
/// `bits |= DISABLED` before paint (card w3-05), which
/// `render_button_with_pseudo` mirrors for the lone root.
///
/// All other pseudo bits (HOVER / ACTIVE / FOCUS) are driven via the
/// sidecar injection path because `Button::paint` does NOT clobber those
/// bits on entry.
fn render_variant(
    variant: ButtonVariant,
    theme_dark: bool,
    pseudo_bits: openapp_widget::PseudoBits,
) -> (u8, u8, u8, u8) {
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
            let is_disabled_cell = pseudo_bits == pseudo::DISABLED;
            let btn = if matches!(variant, ButtonVariant::Primary) {
                // Use the `button()` free-function shape so the
                // default-variant test path (Primary via Button::new)
                // exercises the canonical constructor path; the
                // explicit `.variant(Primary)` is a no-op
                // semantically but the free-function ensures the
                // "default Button::new uses Primary" property is
                // pinned end-to-end.
                let b = button("X");
                if is_disabled_cell {
                    b.disabled(true)
                } else {
                    b
                }
            } else {
                let b = Button::new("X").variant(variant);
                if is_disabled_cell {
                    b.disabled(true)
                } else {
                    b
                }
            };
            let theme = if theme_dark {
                Theme::dark()
            } else {
                Theme::light()
            };
            // For disabled cells the `.disabled(true)` builder is the
            // channel that drives DISABLED (through the mirrored producer);
            // the explicit `0` keeps the harness honest about it.
            let bits = if is_disabled_cell { 0 } else { pseudo_bits };
            render_button_with_pseudo(&btn, &theme, bits)
        })
    })
}

// ════════════════════════════════════════════════════════════════════════
// === BASE CELLS — 5 variants × 2 themes = 10 cells; ALL GREEN ───────
// ════════════════════════════════════════════════════════════════════════
//
// Base cells assert each variant × theme paints the canonical
// `ButtonTheme::*().base.background` palette constant. No pseudo-state
// overlays applied → cascade preserves the base background → paint
// produces the opaque palette color.
//
// AP#18 mechanism witness: reverting `button.rs:632-644` cross-product
// match (e.g., removing the `(Primary, true) =>
// ButtonTheme::primary_dark()` arm) flips the corresponding base cell
// RED. Reverting `palette::PRIMARY_FILL_DARK` to a different
// hex value flips the Primary × Dark × base cell RED.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Button (default = Primary via Button::new) × Light × base paints palette::PRIMARY_FILL_LIGHT per ButtonTheme::primary_light().base.background — Skia raster + sample at center (200, 150)
#[test]
fn d1_button_default_light_base_paints_palette_system_blue_primary_light() {
    let expected = rgba_tuple(palette::PRIMARY_FILL_LIGHT);
    let sampled = render_variant(ButtonVariant::Primary, false, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Button default × Light × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::PRIMARY_FILL_LIGHT) — base.background cascade broken; \
         AP#18 mechanism witness for button.rs:632-644 cross-product match",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Button (default = Primary via Button::new) × Dark × base paints palette::PRIMARY_FILL_DARK per ButtonTheme::primary_dark().base.background — Skia raster + sample at center (200, 150)
#[test]
fn d1_button_default_dark_base_paints_palette_system_blue_primary_dark() {
    let expected = rgba_tuple(palette::PRIMARY_FILL_DARK);
    let sampled = render_variant(ButtonVariant::Primary, true, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Button default × Dark × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::PRIMARY_FILL_DARK)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Light × base paints palette::PRIMARY_FILL_LIGHT per ButtonTheme::primary_light().base.background — Skia raster
#[test]
fn d1_button_primary_light_base_paints_palette_system_blue_primary_light() {
    let expected = rgba_tuple(palette::PRIMARY_FILL_LIGHT);
    let sampled = render_variant(ButtonVariant::Primary, false, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Light × base: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Dark × base paints palette::PRIMARY_FILL_DARK per ButtonTheme::primary_dark().base.background — Skia raster
#[test]
fn d1_button_primary_dark_base_paints_palette_system_blue_primary_dark() {
    let expected = rgba_tuple(palette::PRIMARY_FILL_DARK);
    let sampled = render_variant(ButtonVariant::Primary, true, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Dark × base: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Light × base paints palette::NEUTRAL_FILL_LIGHT per ButtonTheme::secondary_light().base.background — Skia raster
#[test]
fn d1_button_secondary_light_base_paints_palette_secondary_fill_light() {
    let expected = rgba_tuple(palette::NEUTRAL_FILL_LIGHT);
    let sampled = render_variant(ButtonVariant::Secondary, false, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Light × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_FILL_LIGHT)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Dark × base paints palette::NEUTRAL_FILL_DARK per ButtonTheme::secondary_dark().base.background — Skia raster
#[test]
fn d1_button_secondary_dark_base_paints_palette_secondary_fill_dark() {
    let expected = rgba_tuple(palette::NEUTRAL_FILL_DARK);
    let sampled = render_variant(ButtonVariant::Secondary, true, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Dark × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_FILL_DARK)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Light × base paints palette::ERROR_FILL per the light `error` role — Skia raster
#[test]
fn d1_button_destructive_light_base_paints_the_error_role() {
    let expected = rgba_tuple(palette::ERROR_FILL);
    let sampled = render_variant(ButtonVariant::Destructive, false, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Light × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::ERROR_FILL)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Dark × base paints palette::ERROR_FILL per the dark `error` role — Skia raster
#[test]
fn d1_button_destructive_dark_base_paints_the_error_role() {
    let expected = rgba_tuple(palette::ERROR_FILL);
    let sampled = render_variant(ButtonVariant::Destructive, true, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Dark × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::ERROR_FILL)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Light × base paints sentinel-passthrough (TOOLBAR_FILL_TRANSPARENT is alpha-0 → fill_rrect is a no-op → sentinel remains visible) — Skia raster
#[test]
fn d1_button_toolbar_light_base_paints_transparent_passthrough_to_sentinel() {
    // Toolbar's base.background = palette::TOOLBAR_FILL_TRANSPARENT
    // (alpha 0). The intent is "no background fill" — the sentinel-
    // cleared backdrop remains visible at the sample point. This is
    // by-design per `ButtonTheme::toolbar_light().base` and matches
    // the macOS-HIG borderless-button visual.
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, false, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × base: sampled {sampled:?} ≠ expected sentinel {expected:?} \
         — TOOLBAR_FILL_TRANSPARENT alpha-0 base should leave sentinel visible",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Dark × base paints sentinel-passthrough (TOOLBAR_FILL_TRANSPARENT alpha-0 no-op fill) — Skia raster
#[test]
fn d1_button_toolbar_dark_base_paints_transparent_passthrough_to_sentinel() {
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, true, 0);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × base: sampled {sampled:?} ≠ expected sentinel {expected:?}",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === TOOLBAR HOVER + ACTIVE CELLS — 4 cells; ALL GREEN ─────────────
// ════════════════════════════════════════════════════════════════════════
//
// Toolbar's hover/active overlays DO set `background` to a wash
// layer, which card `w3-13` derives from ONE token for both modes and
// both states instead of four baked constants. So the
// cascade-reset defect that breaks the other variants' overlays
// does NOT apply here — the cascade output preserves a
// non-transparent background, and the rasterizer renders the wash
// alpha-blended over the sentinel backdrop.
//
// Expected: `blend_over(WASH, SENTINEL_CLEAR)` per Skia source-over.
// The wash constants are 8-18% black/white alpha values → the blended
// output is the sentinel tinted slightly toward black (light theme)
// or white (dark theme).

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Light × hover paints the stock HOVER layer over the transparent base per defaults::wash(theme, Background, Hover) — Skia raster
#[test]
fn d1_button_toolbar_light_hover_paints_palette_toolbar_hover_wash_light_blended() {
    let expected = expected_with_layer(
        palette::TOOLBAR_FILL_TRANSPARENT,
        false,
        openapp_style::GroundRole::Background,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Toolbar, false, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the stock HOVER layer over the transparent toolbar base — card `w3-13` \
         replaced the four baked TOOLBAR_*_WASH_* constants with one token)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Light × active paints the stock PRESS layer over the transparent base per ButtonTheme::toolbar_light().active.background — Skia raster
#[test]
fn d1_button_toolbar_light_active_paints_palette_toolbar_active_wash_light_blended() {
    let expected = expected_with_layer(
        palette::TOOLBAR_FILL_TRANSPARENT,
        false,
        openapp_style::GroundRole::Background,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Toolbar, false, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the stock PRESS layer over the transparent toolbar base)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Dark × hover paints the stock HOVER layer over the transparent base per defaults::wash(theme, Background, Hover) — Skia raster
#[test]
fn d1_button_toolbar_dark_hover_paints_palette_toolbar_hover_wash_dark_blended() {
    let expected = expected_with_layer(
        palette::TOOLBAR_FILL_TRANSPARENT,
        true,
        openapp_style::GroundRole::Background,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Toolbar, true, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (the stock HOVER layer over the transparent toolbar base — one token, both modes)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Dark × active paints the stock PRESS layer over the transparent base per ButtonTheme::toolbar_dark().active.background — Skia raster
#[test]
fn d1_button_toolbar_dark_active_paints_palette_toolbar_active_wash_dark_blended() {
    let expected = expected_with_layer(
        palette::TOOLBAR_FILL_TRANSPARENT,
        true,
        openapp_style::GroundRole::Background,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Toolbar, true, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × active: sampled {sampled:?} ≠ expected {expected:?} \
         (the stock PRESS layer over the transparent toolbar base)",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === F1-CLOSURE-PENDING CELLS — 26 cells; #[ignore]'d per Option A ═══
// ════════════════════════════════════════════════════════════════════════
//
// Per the maker-honesty disclosure in the file rustdoc: these cells
// share the cascade-reset defect documented in `cascade.rs:53`. The
// production paint-body short-circuits when the pseudo-state overlay
// has no `background` field — the cascade resets background to
// `Paint::TRANSPARENT`, `paint_with_opacity` propagates the
// transparency, and `fill_rrect` becomes a no-op. The sentinel
// backdrop remains visible at the sample point.
//
// **Closure card: P3.7.21 (F1) — see
// `docs/build/phase3.7/p3-7-21-button-hover-defect-fixer.md`.** F1's
// commit will:
// 1. Land the production fix in `cascade.rs` or `button.rs` (the F1
//    maker selects between "make cascade preserve parent.background
//    when local.background is None" vs "make Button's apply-pseudo-
//    states wrapper preserve the base background explicitly").
// 2. Remove the `#[ignore]` annotations on these 26 tests
//    atomically with the production fix landing per closure-sharing
//    §5.
// 3. Verify the GREEN cells above + A2's diagnostic flip GREEN.
//
// Each ignored cell's expected pixel is the alpha-blended palette
// constant; the test bodies are READY to flip GREEN — F1 only needs
// to remove the ignore annotation, not edit assertion expressions.

// ─── Primary × Light ──────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Light × hover paints palette::PRIMARY_FILL_LIGHT + the stock HOVER state layer per defaults::wash::primary_light().hover.opacity — Skia raster with pseudo::HOVER
#[test]
fn d1_button_primary_light_hover_paints_palette_system_blue_primary_light_blended() {
    let expected = expected_with_layer(
        palette::PRIMARY_FILL_LIGHT,
        false,
        openapp_style::GroundRole::Primary,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Primary, false, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Light × hover: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::PRIMARY_FILL_LIGHT with the stock HOVER layer over it — `defaults::wash(theme, ground, Hover)`)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Light × active paints palette::PRIMARY_FILL_LIGHT + the stock PRESS state layer per defaults::wash::primary_light().active.opacity — Skia raster
#[test]
fn d1_button_primary_light_active_paints_palette_system_blue_primary_light_blended() {
    let expected = expected_with_layer(
        palette::PRIMARY_FILL_LIGHT,
        false,
        openapp_style::GroundRole::Primary,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Primary, false, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Light × active: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::PRIMARY_FILL_LIGHT with the stock PRESS layer over it — `defaults::wash(theme, ground, Pressed)`)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Light × focus paints palette::PRIMARY_FILL_LIGHT (focus overlay is Style::default — no visual shift in v0.1; expected = base) — Skia raster
#[test]
fn d1_button_primary_light_focus_paints_palette_system_blue_primary_light() {
    // Focus has no visual overlay in v0.1 (Style::default with all-
    // None fields). Per Decision 5 + spec §6 Pitfall 4: production
    // intent is base.background unchanged at the center sample (any
    // focus-ring paint is OUTSIDE button bounds, not at center).
    // Post-F1, expected = base color opaque.
    let expected = rgba_tuple(palette::PRIMARY_FILL_LIGHT);
    let sampled = render_variant(ButtonVariant::Primary, false, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

/// Card `w3-03`: the stock disabled dim is THE one theme token (Button's own
/// 0.40 is gone) — the cells pin the invariant "disabled paints the fill at
/// the token", read through its one reader, not a copied literal.
fn stock_disabled_opacity(dark: bool) -> f32 {
    // Card `w3-03`: the dim is per theme (each theme's derivation at T = 3.0).
    let theme = if dark {
        openapp_style::Theme::dark()
    } else {
        openapp_style::Theme::light()
    };
    openapp_style::defaults::disabled_opacity(&theme)
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Light × disabled paints palette::PRIMARY_FILL_LIGHT × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::primary_light().disabled.opacity — Skia raster
#[test]
fn d1_button_primary_light_disabled_paints_palette_system_blue_primary_light_blended() {
    let expected =
        expected_base_at_opacity(palette::PRIMARY_FILL_LIGHT, stock_disabled_opacity(false));
    // Disabled is driven by the DISABLED pseudo-state bit on the
    // arena sidecar (per `button.rs:586` reading
    // `bits & pseudo::DISABLED`). The `is_disabled` MaybeSignal path
    // would also work but requires SignalScope hop; the bit-injection
    // path is simpler + deterministic.
    let sampled = render_variant(ButtonVariant::Primary, false, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Light × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Primary × Dark ───────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Dark × hover paints palette::PRIMARY_FILL_DARK + the stock HOVER state layer per defaults::wash::primary_dark().hover.opacity — Skia raster
#[test]
fn d1_button_primary_dark_hover_paints_palette_system_blue_primary_dark_blended() {
    let expected = expected_with_layer(
        palette::PRIMARY_FILL_DARK,
        true,
        openapp_style::GroundRole::Primary,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Primary, true, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Dark × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Dark × active paints palette::PRIMARY_FILL_DARK + the stock PRESS state layer per defaults::wash::primary_dark().active.opacity — Skia raster
#[test]
fn d1_button_primary_dark_active_paints_palette_system_blue_primary_dark_blended() {
    let expected = expected_with_layer(
        palette::PRIMARY_FILL_DARK,
        true,
        openapp_style::GroundRole::Primary,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Primary, true, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Dark × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Dark × focus paints palette::PRIMARY_FILL_DARK (focus overlay is Style::default — no visual shift in v0.1) — Skia raster
#[test]
fn d1_button_primary_dark_focus_paints_palette_system_blue_primary_dark() {
    let expected = rgba_tuple(palette::PRIMARY_FILL_DARK);
    let sampled = render_variant(ButtonVariant::Primary, true, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Primary × Dark × disabled paints palette::PRIMARY_FILL_DARK × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::primary_dark().disabled.opacity — Skia raster
#[test]
fn d1_button_primary_dark_disabled_paints_palette_system_blue_primary_dark_blended() {
    let expected =
        expected_base_at_opacity(palette::PRIMARY_FILL_DARK, stock_disabled_opacity(true));
    let sampled = render_variant(ButtonVariant::Primary, true, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Primary × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Secondary × Light ────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Light × hover paints the secondary-grounded HOVER layer over the opaque neutral fill (defaults::wash(theme, Secondary, Hover); it replaced the solid neutral_fill_hover step in card w3-13) (the 0.85 whole-button opacity dim was retired — it let the backdrop bleed through and read as a smudged shadow) — Skia raster
#[test]
fn d1_button_secondary_light_hover_paints_palette_secondary_fill_light_blended() {
    let expected = expected_with_layer(
        palette::NEUTRAL_FILL_LIGHT,
        false,
        openapp_style::GroundRole::Secondary,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Secondary, false, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Light × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Light × active paints palette::NEUTRAL_FILL_LIGHT + the stock PRESS state layer per defaults::wash::secondary_light().active.opacity — Skia raster
#[test]
fn d1_button_secondary_light_active_paints_palette_secondary_fill_light_blended() {
    let expected = expected_with_layer(
        palette::NEUTRAL_FILL_LIGHT,
        false,
        openapp_style::GroundRole::Secondary,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Secondary, false, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Light × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Light × focus paints palette::NEUTRAL_FILL_LIGHT (focus overlay no-op in v0.1) — Skia raster
#[test]
fn d1_button_secondary_light_focus_paints_palette_secondary_fill_light() {
    let expected = rgba_tuple(palette::NEUTRAL_FILL_LIGHT);
    let sampled = render_variant(ButtonVariant::Secondary, false, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Light × disabled paints palette::NEUTRAL_FILL_LIGHT × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::secondary_light().disabled.opacity — Skia raster
#[test]
fn d1_button_secondary_light_disabled_paints_palette_secondary_fill_light_blended() {
    let expected =
        expected_base_at_opacity(palette::NEUTRAL_FILL_LIGHT, stock_disabled_opacity(false));
    let sampled = render_variant(ButtonVariant::Secondary, false, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Light × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Secondary × Dark ─────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Dark × hover paints the secondary-grounded HOVER layer over the opaque neutral fill (defaults::wash(theme, Secondary, Hover)) (the 0.85 whole-button opacity dim was retired — see the light twin) — Skia raster
#[test]
fn d1_button_secondary_dark_hover_paints_palette_secondary_fill_dark_blended() {
    let expected = expected_with_layer(
        palette::NEUTRAL_FILL_DARK,
        true,
        openapp_style::GroundRole::Secondary,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Secondary, true, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Dark × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Dark × active paints palette::NEUTRAL_FILL_DARK + the stock PRESS state layer per defaults::wash::secondary_dark().active.opacity — Skia raster
#[test]
fn d1_button_secondary_dark_active_paints_palette_secondary_fill_dark_blended() {
    let expected = expected_with_layer(
        palette::NEUTRAL_FILL_DARK,
        true,
        openapp_style::GroundRole::Secondary,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Secondary, true, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Dark × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Dark × focus paints palette::NEUTRAL_FILL_DARK (focus overlay no-op in v0.1) — Skia raster
#[test]
fn d1_button_secondary_dark_focus_paints_palette_secondary_fill_dark() {
    let expected = rgba_tuple(palette::NEUTRAL_FILL_DARK);
    let sampled = render_variant(ButtonVariant::Secondary, true, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Secondary × Dark × disabled paints palette::NEUTRAL_FILL_DARK × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::secondary_dark().disabled.opacity — Skia raster
#[test]
fn d1_button_secondary_dark_disabled_paints_palette_secondary_fill_dark_blended() {
    let expected =
        expected_base_at_opacity(palette::NEUTRAL_FILL_DARK, stock_disabled_opacity(true));
    let sampled = render_variant(ButtonVariant::Secondary, true, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Secondary × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Destructive × Light ──────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Light × hover paints palette::ERROR_FILL + the stock HOVER state layer per defaults::wash::destructive_light().hover.opacity — Skia raster
#[test]
fn d1_button_destructive_light_hover_paints_the_error_role_blended() {
    let expected = expected_with_layer(
        palette::ERROR_FILL,
        false,
        openapp_style::GroundRole::Error,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Destructive, false, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Light × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Light × active paints palette::ERROR_FILL + the stock PRESS state layer per defaults::wash::destructive_light().active.opacity — Skia raster
#[test]
fn d1_button_destructive_light_active_paints_the_error_role_blended() {
    let expected = expected_with_layer(
        palette::ERROR_FILL,
        false,
        openapp_style::GroundRole::Error,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Destructive, false, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Light × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Light × focus paints palette::ERROR_FILL (focus overlay no-op in v0.1) — Skia raster
#[test]
fn d1_button_destructive_light_focus_paints_the_error_role() {
    let expected = rgba_tuple(palette::ERROR_FILL);
    let sampled = render_variant(ButtonVariant::Destructive, false, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Light × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Light × disabled paints palette::ERROR_FILL × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::destructive_light().disabled.opacity — Skia raster
#[test]
fn d1_button_destructive_light_disabled_paints_the_error_role_blended() {
    let expected = expected_base_at_opacity(palette::ERROR_FILL, stock_disabled_opacity(false));
    let sampled = render_variant(ButtonVariant::Destructive, false, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Light × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Destructive × Dark ───────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Dark × hover paints palette::ERROR_FILL + the stock HOVER state layer per defaults::wash::destructive_dark().hover.opacity — Skia raster
#[test]
fn d1_button_destructive_dark_hover_paints_the_error_role_blended() {
    let expected = expected_with_layer(
        palette::ERROR_FILL,
        true,
        openapp_style::GroundRole::Error,
        openapp_style::defaults::WashState::Hover,
    );
    let sampled = render_variant(ButtonVariant::Destructive, true, pseudo::HOVER);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Dark × hover: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Dark × active paints palette::ERROR_FILL + the stock PRESS state layer per defaults::wash::destructive_dark().active.opacity — Skia raster
#[test]
fn d1_button_destructive_dark_active_paints_the_error_role_blended() {
    let expected = expected_with_layer(
        palette::ERROR_FILL,
        true,
        openapp_style::GroundRole::Error,
        openapp_style::defaults::WashState::Pressed,
    );
    let sampled = render_variant(ButtonVariant::Destructive, true, pseudo::ACTIVE);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Dark × active: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Dark × focus paints palette::ERROR_FILL (focus overlay no-op in v0.1) — Skia raster
#[test]
fn d1_button_destructive_dark_focus_paints_the_error_role() {
    let expected = rgba_tuple(palette::ERROR_FILL);
    let sampled = render_variant(ButtonVariant::Destructive, true, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Dark × focus: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Destructive × Dark × disabled paints palette::ERROR_FILL × the ONE disabled dim (`defaults::disabled_opacity`) per ButtonTheme::destructive_dark().disabled.opacity — Skia raster
#[test]
fn d1_button_destructive_dark_disabled_paints_the_error_role_blended() {
    let expected = expected_base_at_opacity(palette::ERROR_FILL, stock_disabled_opacity(true));
    let sampled = render_variant(ButtonVariant::Destructive, true, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Destructive × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?}",
    );
}

// ─── Toolbar × {Light, Dark} × {focus, disabled} ──────────────────────
//
// Per spec Decision 4: Toolbar's focus + disabled overlays share the
// same opacity-only / Style::default defect shape as the other
// variants. NOT N/A (Toolbar disabled DOES exist in production at
// `theme.rs:434-437` and `:462-465`). F1 closes the same way.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Light × focus paints sentinel-passthrough (Toolbar base is transparent + focus overlay no-op) — Skia raster
#[test]
fn d1_button_toolbar_light_focus_paints_transparent_passthrough_to_sentinel() {
    // Post-F1 intent: Toolbar's focus overlay is Style::default (no
    // shift); the base is transparent; the center sample remains the
    // sentinel-cleared backdrop. (Focus-ring paint is OUTSIDE bounds
    // and not at the center sample point.)
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, false, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × focus: sampled {sampled:?} ≠ expected sentinel {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Light × disabled paints sentinel-passthrough (Toolbar base transparent × 0.40 disabled opacity = still transparent) — Skia raster
#[test]
fn d1_button_toolbar_light_disabled_paints_transparent_passthrough_to_sentinel() {
    // Toolbar base is TOOLBAR_FILL_TRANSPARENT (alpha 0). Multiplying
    // alpha-0 by disabled.opacity = 0.40 stays alpha-0. fill_rrect
    // with transparent paint is a no-op → sentinel visible at center.
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, false, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Light × disabled: sampled {sampled:?} ≠ expected sentinel {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Dark × focus paints sentinel-passthrough — Skia raster
#[test]
fn d1_button_toolbar_dark_focus_paints_transparent_passthrough_to_sentinel() {
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, true, pseudo::FOCUS);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × focus: sampled {sampled:?} ≠ expected sentinel {expected:?}",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=ButtonVariant::Toolbar × Dark × disabled paints sentinel-passthrough — Skia raster
#[test]
fn d1_button_toolbar_dark_disabled_paints_transparent_passthrough_to_sentinel() {
    let expected = rgba_tuple(SENTINEL_CLEAR);
    let sampled = render_variant(ButtonVariant::Toolbar, true, pseudo::DISABLED);
    assert!(
        close_enough(sampled, expected, 4),
        "Toolbar × Dark × disabled: sampled {sampled:?} ≠ expected sentinel {expected:?}",
    );
}

// ─── Compile-time witnesses: A1 palette constants referenced ──────────
//
// Per AC 4 + palette-reference BINDING: every assertion above
// references a `palette::*` constant. The compile-time `const _` pins
// below ensure the referenced constants compile against `Color` — if
// A1 renames or removes any, the file fails compilation before any
// test runs.

#[allow(dead_code)]
const _PIN_PRIMARY_FILL_LIGHT: Color = palette::PRIMARY_FILL_LIGHT;
#[allow(dead_code)]
const _PIN_PRIMARY_FILL_DARK: Color = palette::PRIMARY_FILL_DARK;
#[allow(dead_code)]
const _PIN_SECONDARY_FILL_LIGHT: Color = palette::NEUTRAL_FILL_LIGHT;
#[allow(dead_code)]
const _PIN_SECONDARY_FILL_DARK: Color = palette::NEUTRAL_FILL_DARK;
#[allow(dead_code)]
const _PIN_ERROR_FILL: Color = palette::ERROR_FILL;
#[allow(dead_code)]
const _PIN_TOOLBAR_FILL_TRANSPARENT: Color = palette::TOOLBAR_FILL_TRANSPARENT;
// card `w3-13`: the four `_PIN_TOOLBAR_*_WASH_*` pins went with the constants
// themselves — the toolbar's layer comes from `theme.wash` now.

// ─── Compile-time witness: ButtonTheme constructors referenced ────────
//
// CARD B1: the `ButtonTheme::*_{light,dark}()` constructors are gone — a
// button's default appearance is the token-driven `defaults::button_slots` pack.
// Touch each variant of that pack so a future refactor renaming the default
// surface surfaces an error here (the successor of the retired ctor anchor).
#[allow(dead_code)]
fn _button_variant_defaults_referenced() {
    use openapp_style::{defaults, ButtonVariantKind, Theme};
    for kind in [
        ButtonVariantKind::Primary,
        ButtonVariantKind::Secondary,
        ButtonVariantKind::Destructive,
        ButtonVariantKind::Toolbar,
    ] {
        let _ = defaults::button_slots(&Theme::light(), kind);
        let _ = defaults::button_slots(&Theme::dark(), kind);
    }
}
