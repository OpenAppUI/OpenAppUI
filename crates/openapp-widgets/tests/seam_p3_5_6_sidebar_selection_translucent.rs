//! **P3.5.6 carrier — Sidebar selection translucent chrome.**
//!
//! Maps 1-to-1 to
//! `docs/build/phase3.5/p3-5-6-sidebar-nav-row-selection-translucent-chrome.md`.
//! Cell sub-axis: **D7 × L5 — paint-chrome**.
//!
//! # AP#15 BINDING — was RED on main `d7371b5`; now GREEN at carrier
//!
//! Pre-fix: `Sidebar::paint` paints (a) full-width background fill,
//! (b) resize-handle indicator. NO per-row selection chrome. The
//! selected-row visual in `examples/todo` is purely a `Button`
//! widget's solid-fill — not a Sidebar-painted translucent overlay.
//!
//! Post-fix (this card P3.5.6): a new
//! [`openapp_widgets::SelectableRow`] widget paints a translucent
//! `0x8E_8E_93` (~15% alpha `secondaryLabel` grey) overlay on its
//! bounds when `selected.get() == true`. The overlay is theme-blind
//! by `theme.secondary` palette identity (light + dark both
//! `#8E8E93`).
//!
//! # Test mechanism — direct widget paint, pixel sample
//!
//! Build a `SelectableRow` with `selected = true`; paint into an
//! offscreen Skia raster surface over a sentinel-cleared backdrop;
//! sample a pixel inside the row's bounds. Pre-fix the body was
//! `panic!` (the gate-marker the P3.5.0 maker landed); post-fix the
//! body asserts the sampled pixel is the alpha-blended composite of
//! the overlay over the sentinel — the mechanism witness that the
//! overlay paint actually fires.
//!
//! Closure-sharing: `crates/openapp-widgets/src/selectable_row.rs`
//! (`SelectableRow` widget) co-lands with this test in the same atomic
//! commit per AP#7 + protocol §5.
//!
//! # Card `w3-03` — the selection is a ROLE (owner ruling)
//!
//! The theme-blind translucent grey is gone. A selected SelectableRow (never
//! focused) paints the QUIET selected-row fill,
//! `defaults::selected_row(theme, false)` — the theme's page ink at 0x18,
//! opaque (≈ the old grey composite over white). The translucency and
//! theme-blindness pins below are INVERTED accordingly (and renamed).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::Theme;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets::{selectable_row, SelectableRow};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Empty leaf for child slot — paints nothing so the overlay
//     dominates the sampled pixel without Button glyph/fill interference.

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ─── Main-thread worker (P1.1 thread-affinity pattern) ───────────────────

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Surface + render harness ─────────────────────────────────────────────

const SURFACE_W: i32 = 200;
const SURFACE_H: i32 = 50;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Cleared-background color (a uniform sentinel not equal to any
/// blended-overlay color we'd expect). Used both to verify the
/// widget actually painted and to compute the alpha-blended
/// composite expected RGB.
const SENTINEL_CLEAR: Color = Color::rgba(0xFF, 0xFF, 0xFF, 0xFF);

/// Render `widget` into a fresh surface over the sentinel-clear
/// backdrop under the given theme. Returns the sampled pixel as a
/// canonical RGBA byte tuple.
fn render_and_sample(
    widget: &dyn Widget,
    bounds: Rect,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel.
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = (theme).clone();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, widget, bounds);
    }

    let mut painted_surface =
        drain_test_painter(painter).expect("test-mode painter must yield surface");

    let canonical = ImageInfo::new(
        (SURFACE_W, SURFACE_H),
        ColorType::RGBA8888,
        skia_safe::AlphaType::Premul,
        None,
    );
    let row_bytes = (SURFACE_W as usize) * 4;
    let mut bytes = vec![0u8; (SURFACE_W as usize) * (SURFACE_H as usize) * 4];
    let ok = painted_surface.read_pixels(&canonical, &mut bytes, row_bytes, (0, 0));
    assert!(ok, "Surface::read_pixels failed");

    let idx = ((sample_y as usize) * (SURFACE_W as usize) + (sample_x as usize)) * 4;
    (bytes[idx], bytes[idx + 1], bytes[idx + 2], bytes[idx + 3])
}

/// The expected pixel of the selected-row fill over `SENTINEL_CLEAR` under
/// `Theme::light()` — [`expected_fill_over_sentinel`] for the light theme.
fn expected_overlay_over_sentinel() -> (u8, u8, u8, u8) {
    expected_fill_over_sentinel(&Theme::light())
}

/// Card `w3-03`: the Skia source-over composite of the QUIET selected-row
/// fill — `Theme::derived_selection_inactive`, the page ink at the owner's
/// 0x18, TRANSLUCENT (the P3.5.6 overlay shape again) — over `SENTINEL_CLEAR`.
fn expected_fill_over_sentinel(theme: &Theme) -> (u8, u8, u8, u8) {
    let overlay = theme.derived_selection_inactive().resolve(theme);
    let alpha_norm = (overlay.a() as f32) / 255.0;
    let inv = 1.0 - alpha_norm;
    let blend = |o: u8, b: u8| -> u8 {
        let v = (o as f32) * alpha_norm + (b as f32) * inv;
        v.round().clamp(0.0, 255.0) as u8
    };
    (
        blend(overlay.r(), SENTINEL_CLEAR.r()),
        blend(overlay.g(), SENTINEL_CLEAR.g()),
        blend(overlay.b(), SENTINEL_CLEAR.b()),
        0xFF,
    )
}

/// ±2 per-channel tolerance for the Skia premul-roundtrip rounding.
fn assert_pixel_eq(sampled: (u8, u8, u8, u8), expected: (u8, u8, u8, u8), ctx: &str) {
    let (sr, sg, sb, sa) = sampled;
    let (er, eg, eb, ea) = expected;
    let tol = 2_i32;
    let dr = (sr as i32 - er as i32).abs();
    let dg = (sg as i32 - eg as i32).abs();
    let db = (sb as i32 - eb as i32).abs();
    let da = (sa as i32 - ea as i32).abs();
    assert!(
        dr <= tol && dg <= tol && db <= tol && da <= tol,
        "{}: sampled ({}, {}, {}, {}) but expected ({}, {}, {}, {}) (tol ±{})",
        ctx,
        sr,
        sg,
        sb,
        sa,
        er,
        eg,
        eb,
        ea,
        tol,
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Carrier diagnostic
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.6 carrier — replaces P3.5.0's #[ignore]-gated `panic!` body.**
///
/// Mechanism witness: build a `SelectableRow` with `selected = true`,
/// paint it, sample a pixel — the result is the alpha-blended
/// quiet selected-row fill (the translucent inactive selection, card `w3-03`) over the
/// sentinel-white backdrop. If a future maker reverts the overlay
/// paint in `selectable_row.rs::paint`, the sampled pixel reverts to
/// pure sentinel white and this test flips RED — the AP#18
/// load-bearing-mechanism contract.
// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=mechanism-witness; mechanism=sidebar-selected-row-paints-translucent-overlay-not-solid-button-fill
#[test]
fn seam_p3_5_6_sidebar_selected_row_translucent_overlay() {
    let expected = expected_overlay_over_sentinel();
    let sampled = on_main(|| {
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
            let selected = Signal::<bool>::new(true);
            let row: SelectableRow = selectable_row(EmptyLeaf).selected(selected);
            let theme = Theme::light();
            // Sample at (10, 10) — inside the row's bounds, well
            // before any child label glyph paints (the button paints
            // OVER the overlay at its own bounds; sampling at the
            // edge keeps the result the overlay-composite pixel).
            render_and_sample(&row, FULL_BOUNDS, &theme, 1, 1)
        })
    });
    assert_pixel_eq(
        sampled,
        expected,
        "P3.5.6 carrier — SelectableRow with selected=true paints the quiet \
         selected-row fill (the translucent inactive selection, card w3-03) over the sentinel",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on test 1 — alpha-translucent pin
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.6 follow-on #1 — the unfocused selection is the QUIET fill.**
///
/// Card `w3-03` INVERTED the pre-w3-03 "translucent, not solid" pin: the
/// selection is now a role. An unfocused (SelectableRow is never focused)
/// selected row paints the quiet inactive fill — NOT the accent
/// `selection` fill a focused collection takes, and not nothing.
// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=mechanism-witness; mechanism=selectable-row-unfocused-selection-is-the-quiet-inactive-fill; was-secondary-role-not-the-accent
#[test]
fn p3_5_6_unfocused_selection_is_the_quiet_inactive_fill() {
    let sampled = on_main(|| {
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
            let selected = Signal::<bool>::new(true);
            let row: SelectableRow = openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(selected)
            });
            let theme = Theme::light();
            render_and_sample(&row, FULL_BOUNDS, &theme, 1, 1)
        })
    });
    let theme = Theme::light();
    // Witness (a): NOT the accent selection fill (the focused look).
    let accent = theme.selection;
    assert!(
        !(sampled.0 == accent.r() && sampled.1 == accent.g() && sampled.2 == accent.b()),
        "w3-03 — an unfocused selected row must not paint the ACCENT selection \
         fill ({sampled:?}); that is the focused collection's look"
    );
    // Witness (b): NOT the raw sentinel (no fill painted at all).
    let is_raw_sentinel = sampled.0 == SENTINEL_CLEAR.r()
        && sampled.1 == SENTINEL_CLEAR.g()
        && sampled.2 == SENTINEL_CLEAR.b();
    assert!(
        !is_raw_sentinel,
        "P3.5.6 — sampled pixel == raw sentinel; no selection fill was painted"
    );
    // Witness (c): exactly the quiet role.
    assert_pixel_eq(
        sampled,
        expected_fill_over_sentinel(&theme),
        "w3-03 — the unfocused selection is the quiet inactive fill",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on test 2 — cross-state pin (selected vs default)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.6 follow-on #2 — cross-state pin.**
///
/// Toggle `selected` across {true, false} on equivalent rows. The
/// SELECTED row's pixel is the blended composite; the DEFAULT row's
/// pixel is the raw sentinel (no overlay painted). Per spec
/// Pitfall 3, "hover" state is paint-equivalent to "default" in
/// v0.1 (no hover signal in the runtime's event surface yet); the
/// test asserts the {selected, default} contrast directly.
// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=mechanism-witness; mechanism=selectable-row-paints-overlay-iff-selected-signal-true-cross-state-distinctness
#[test]
fn p3_5_6_cross_state_pin() {
    let (selected_px, default_px) = on_main(|| {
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

            // Selected row — overlay paints.
            let sel_signal = Signal::<bool>::new(true);
            let sel_row: SelectableRow = openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(sel_signal)
            });
            let sel = render_and_sample(&sel_row, FULL_BOUNDS, &theme, 1, 1);

            // Default (unselected) row — NO overlay should paint.
            let def_signal = Signal::<bool>::new(false);
            let def_row: SelectableRow = selectable_row(EmptyLeaf).selected(def_signal);
            let def = render_and_sample(&def_row, FULL_BOUNDS, &theme, 1, 1);

            (sel, def)
        })
    });

    // Selected pixel ≈ overlay-composite.
    let expected_selected = expected_overlay_over_sentinel();
    assert_pixel_eq(
        selected_px,
        expected_selected,
        "P3.5.6 cross-state pin — selected row paints overlay composite",
    );

    // Default pixel == raw sentinel (no overlay).
    let expected_default = (
        SENTINEL_CLEAR.r(),
        SENTINEL_CLEAR.g(),
        SENTINEL_CLEAR.b(),
        SENTINEL_CLEAR.a(),
    );
    assert_pixel_eq(
        default_px,
        expected_default,
        "P3.5.6 cross-state pin — default (unselected) row paints \
         NO overlay; sampled pixel == raw sentinel",
    );

    // Distinctness witness: the two pixels MUST differ. A maker who
    // accidentally drops the `if is_selected` guard in the paint body
    // would paint the overlay regardless of state — this assertion
    // catches that.
    assert_ne!(
        selected_px, default_px,
        "P3.5.6 cross-state pin — selected and default pixels are \
         IDENTICAL; the overlay paint is not gated on selected.get() == true \
         (paint fires unconditionally, OR signal subscription is broken)"
    );
}

// ═══════════════════════════════════════════════════════════════════════
// Follow-on test 3 — cross-theme cascade pin (light + dark)
// ═══════════════════════════════════════════════════════════════════════

/// **P3.5.6 follow-on #3 — the selection follows each theme's role.**
///
/// Card `w3-03` INVERTED the pre-w3-03 theme-blind ship-gate: the selected
/// fill is each theme's page ink at 0x18, so light and dark differ.
// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=selectable-row-selection-fill-follows-each-themes-secondary-role
#[test]
fn p3_5_6_cross_theme_selection_follows_the_role() {
    let (light_px, dark_px) = on_main(|| {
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
            let sel_light = Signal::<bool>::new(true);
            let row_light: SelectableRow = selectable_row(EmptyLeaf).selected(sel_light);
            let light = render_and_sample(&row_light, FULL_BOUNDS, &Theme::light(), 1, 1);

            let sel_dark = Signal::<bool>::new(true);
            let row_dark: SelectableRow = selectable_row(EmptyLeaf).selected(sel_dark);
            let dark = render_and_sample(&row_dark, FULL_BOUNDS, &Theme::dark(), 1, 1);

            (light, dark)
        })
    });
    assert_pixel_eq(
        light_px,
        expected_fill_over_sentinel(&Theme::light()),
        "w3-03 — selection under Theme::light() is its quiet inactive fill",
    );
    assert_pixel_eq(
        dark_px,
        expected_fill_over_sentinel(&Theme::dark()),
        "w3-03 — selection under Theme::dark() is its quiet inactive fill",
    );
    assert_ne!(
        (light_px.0, light_px.1, light_px.2),
        (dark_px.0, dark_px.1, dark_px.2),
        "w3-03 — the selection is a ROLE: light and dark must differ"
    );
}
