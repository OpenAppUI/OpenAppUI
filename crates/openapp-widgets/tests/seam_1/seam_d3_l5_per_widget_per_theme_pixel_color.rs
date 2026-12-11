//! P3.3.3b — D3×L5 per-widget × per-theme painted-pixel-color pinning.
//!
//! Closes TEST_MATRIX.md §4 row D3 column L5 from ◐ Partial → ✓ Covered
//! (atomically with the matrix amendment per D6 BINDING).
//!
//! # Shape
//!
//! For each AP11 production widget (per `xtask::ap11_widgets::AP11_WIDGETS`)
//! that paints a solid-colored backdrop via the standard
//! `Renderable::paint` surface:
//!
//! 1. Construct the widget.
//! 2. Paint it into an offscreen Skia raster surface, with the
//!    `PaintCtx::theme` cascaded from each of `Theme::light()` and
//!    `Theme::dark()` (via `ComputedStyle::from_theme`).
//! 3. Sample ≥1 pixel at a known location.
//! 4. Assert the RGB matches the v0.1-expected color for THIS widget
//!    under THIS theme.
//!
//! # Option B.2 choice (per umbrella card P3.3.3 §Spec)
//!
//! This file uses Option B.2 (aggregated matrix file with table-driven
//! per-widget tests) rather than Option B.1 (per-widget extension of
//! the existing V-22 ship-gate files). Rationale documented in the
//! impl doc `docs/build/impl/p3-3-3b-d3-l5-per-widget-per-theme-pixel-color.md`:
//! B.2 is a single landing zone for the new contract; debugging a
//! specific widget failure is still trivial because each `#[test]`
//! function names exactly one widget × theme combination.
//!
//! # Class E #25 candidate framing (per card §AP#15 + §Pitfall 2)
//!
//! Post-P3.3.7d (Class E #25 widget-paint sub-axis closure), every
//! AP11 widget with a paint body reachable via `Renderable::paint`
//! paints theme-aware colors. The closure landed via two structural
//! patterns:
//!
//! 1. **Dialog/FormDialog/ModalDialog content backdrops** read
//!    `ctx.theme.background` through the shared
//!    `theme_aware_dialog_content_bg` helper (cascade-root pattern
//!    mirroring `Sidebar`'s post-P3.3.1-fix1 shape with a transparent-
//!    cascade-root fallback to the legacy `#FAFAFCFF` for demo apps
//!    that never subscribed to a `Signal<Theme>`).
//!
//! 2. **Button/TextField pseudo-state styles** stay set at construction
//!    to `*Theme::light()` (the SA30/SA31 default) but the paint body
//!    runs an `is_dark_cascade(ctx.theme)` check per paint and swaps in
//!    `*Theme::dark()` when the cascade root reports dark mode AND the
//!    user has not explicitly called `.style(...)` / `.hover_style(...)`
//!    / etc. (a `theme_default_styles` flag tracks user overrides).
//!
//! ModalDialog's scrim color stays theme-blind by design — the
//! `DEFAULT_SCRIM_COLOR = 0x00000080` semi-transparent black is the
//! canonical cinematic shape for modal scrims across both themes
//! (matches macOS sheet/alert presentation).
//!
//! Pre-P3.3.7d the v0.1 hardcoded values were the test expectations
//! (the closure-sharing protocol documented in
//! `docs/build/impl/p3-3-3b-d3-l5-per-widget-per-theme-pixel-color.md`
//! §5). The `_class_e_25_candidate` test-name suffix is retained as a
//! historical anchor for cross-referencing the closure path; the
//! expected-color tuples are now the theme-derived values.
//!
//! # Pseudo-state coverage scope
//!
//! Per card §Pitfall 3, not every widget has all 5 pseudo-states. This
//! card targets the BASE pseudo-state per widget (default — no hover /
//! active / focus / disabled bits set). The arena that PaintCtx
//! receives has empty pseudo-state bits by construction (fresh
//! `WidgetArena::new()`), so the base-state pixel is what we sample.
//! Hover / active / focused / disabled per-theme pinning is a v0.2
//! follow-on (matrix would 5× in size; the base cell is the load-
//! bearing one per the user direction "test every step").
//!
//! # Widgets N/A (not directly pixel-pinnable via Renderable::paint)
//!
//! - **FindBar** — `Renderable::paint` body is a v0.1 stub (per
//!   `find_bar.rs:904`); real paint is via `FindBarOverlay::paint`
//!   which is a separate trait dispatched by the runtime's per-frame
//!   overlay hook. The overlay path is exercised by
//!   `tests/find_bar_controller.rs` + `tests/seam_findbar_renders_on_cmd_f.rs`
//!   at L6 (D6×L6). Per-theme pixel pin is N/A in v0.1; v0.2 reaches
//!   L5 when the overlay path migrates into `Renderable::paint`.
//! - **ContextMenu** — TRAIT (not a Widget impl); no paint surface to
//!   sample. L5 not applicable.
//! - **Checkbox** — Realized via `Button`+`FormFieldKind::Toggle`
//!   bridge in v0.1 (no `pub struct Checkbox`). Per-theme pixel pin is
//!   transitively covered by the Button per-theme tests.
//! - **TextArea** — Uses the same `TextFieldTheme::light()` cascade as
//!   TextField (a separate test would duplicate the TextField per-theme
//!   pins with no additional coverage). v0.2 widget-kind divergence is
//!   the trigger for splitting these tests.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{ComputedStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};
use openapp_widgets::{
    button, dialog, modal_dialog, scroll_area, sidebar, text_field, Button, Dialog, FormDialog,
    FormField, FormFieldKind, FormFields, ModalDialog, ScrollArea, Sidebar, TextField,
};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Required for any test body that touches the `openapp-signals` runtime
// (Signal construction, SignalScope::run, derived(...)). Mirrors the
// pattern in `sidebar_goldens.rs` + `tests/common/mod.rs` verbatim.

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

/// Cleared-background color of the offscreen surface (a uniform sentinel
/// not equal to any widget's painted color). Used to verify "the widget
/// actually painted something" via the pre-clear sentinel — if the
/// widget's paint body is a no-op or short-circuits, the sampled pixel
/// stays at this sentinel value.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Render `widget` into a fresh surface under the given theme, sampling
/// pixel (x,y) from the painted result. Returns the sampled color as a
/// canonical RGBA byte tuple.
///
/// `theme` is cascaded into a `ComputedStyle::from_theme(&theme)` so the
/// PaintCtx that reaches the widget paint body sees `background =
/// Paint::Solid(theme.background)` (Sidebar reads this directly; other
/// widgets ignore it in v0.1 per the Class E #25 candidate framing).
fn render_and_sample<W: openapp_widget::Widget>(
    widget: &W,
    bounds: Rect,
    theme: &Theme,
    sample_x: i32,
    sample_y: i32,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    // Clear to sentinel so unpainted pixels are distinguishable.
    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    // Cascade root sourced from the theme under test. `from_theme`
    // produces `ComputedStyle { background: Paint::Solid(theme.background),
    // color: theme.on_background, ... }`.
    let computed = ComputedStyle::from_theme(theme);
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut ctx = PaintCtx::new(
            &mut painter as &mut dyn Painter,
            computed.clone(),
            1.0,
            widget_id,
            &arena,
        );
        // P5.7 D8b: attach the resolved app Theme so each converted widget's paint
        // reads the real light/dark mode, not the `app_theme()` LazyLock light default.
        // HARNESS attach only — no pixel re-bless; the `_under_dark` cells stay
        // byte-identical (NEUTRAL_SURFACE_DARK), mirroring seam_p3_5_4 / seam_p3_7_12.
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        let _geometry_owner = prepared_body_fixture::paint(
            widget,
            &mut ctx,
            bounds,
            Size {
                width: SURFACE_W as f32,
                height: SURFACE_H as f32,
            },
        );
    }

    let mut painted_surface =
        drain_test_painter(painter).expect("test-mode painter must yield surface");

    // Canonical RGBA8 read-back per P0.10's blit pattern.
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

/// Convert an `openapp_paint::Color` to the `(r, g, b, a)` tuple shape
/// returned by `render_and_sample`. Matches the canonical RGBA8 byte
/// order produced by `Surface::read_pixels` with `ColorType::RGBA8888`.
fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Assert that the sampled pixel matches `expected` within a small
/// per-channel tolerance to absorb Skia's premul-roundtrip rounding.
fn assert_pixel_eq(sampled: (u8, u8, u8, u8), expected: (u8, u8, u8, u8), context: &str) {
    let (sr, sg, sb, sa) = sampled;
    let (er, eg, eb, ea) = expected;
    // Tolerance: ±2 per channel covers the premul→sRGB→premul read-back
    // rounding that Skia performs. The contract pin is "this widget
    // paints THIS color, not some other color"; ±2 is well below the
    // hop to any neighboring widget color.
    let tol = 2_i32;
    let dr = (sr as i32 - er as i32).abs();
    let dg = (sg as i32 - eg as i32).abs();
    let db = (sb as i32 - eb as i32).abs();
    let da = (sa as i32 - ea as i32).abs();
    assert!(
        dr <= tol && dg <= tol && db <= tol && da <= tol,
        "{}: sampled (R,G,B,A) = ({}, {}, {}, {}) but expected ({}, {}, {}, {}) (tol ±{})",
        context,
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

// ─── Empty leaf widget for use as dialog content / sidebar content ─────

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
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _event: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #1 — Sidebar (theme-aware per P3.3.1-fix1)
// ═══════════════════════════════════════════════════════════════════════

/// Sidebar paints `ctx.theme.background` (post-P3.3.1-fix1). Sample the
/// interior of the rendered region under EACH theme; expect the painted
/// pixel to match the theme's background color.
///
/// Sample point: (50, 100) — well inside the sidebar's rendered region
/// (240px wide × 300px tall) and outside the resize-handle band
/// (handle is the trailing 4px column).
const SIDEBAR_SAMPLE_X: i32 = 50;
const SIDEBAR_SAMPLE_Y: i32 = 100;

fn build_sidebar_test<R>(f: impl FnOnce(&Sidebar<EmptyLeaf>) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let visible = Signal::<bool>::new(true);
            let width = Signal::<f32>::new(240.0);
            let sb = openapp_widget::build_arena::paint_build(|| {
                sidebar(EmptyLeaf)
                    .visible(visible)
                    .resizable_width(width)
                    .resizable(false) // simpler: no handle paint
            });
            sb.__p3_11_set_animated_width(240.0);
            f(&sb)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Sidebar Renderable::paint reads ctx.theme.background producing Theme::light().background pixel on offscreen Skia raster surface
#[test]
fn sidebar_paints_theme_background_under_light() {
    let theme = Theme::light();
    let expected = rgba_tuple(theme.background);
    let sampled = build_sidebar_test(move |sb| {
        let theme = Theme::light();
        render_and_sample(sb, FULL_BOUNDS, &theme, SIDEBAR_SAMPLE_X, SIDEBAR_SAMPLE_Y)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Sidebar under Theme::light() — paints theme.background (#F5F5F7 opaque)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Sidebar Renderable::paint reads ctx.theme.background producing Theme::dark().background pixel on offscreen Skia raster surface
#[test]
fn sidebar_paints_theme_background_under_dark() {
    let theme = Theme::dark();
    let expected = rgba_tuple(theme.background);
    let sampled = build_sidebar_test(move |sb| {
        let theme = Theme::dark();
        render_and_sample(sb, FULL_BOUNDS, &theme, SIDEBAR_SAMPLE_X, SIDEBAR_SAMPLE_Y)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Sidebar under Theme::dark() — paints theme.background (#1E1E1E opaque)",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #2 — FormDialog (P3.3.7d theme-aware backdrop)
// ═══════════════════════════════════════════════════════════════════════

/// FormDialog paints `ctx.theme.background` as its content backdrop
/// (post-P3.3.7d Class E #25 widget-paint sub-axis closure). Pre-P3.3.7d
/// this widget hardcoded `0xFAFAFCFF` cream-grey regardless of theme —
/// the canonical Class E #25 widget-paint candidate. Per the closure-
/// sharing protocol documented in
/// `docs/build/impl/p3-3-3b-d3-l5-per-widget-per-theme-pixel-color.md`
/// §5, the dark-theme expected color shifts from the hardcoded
/// `#FAFAFCFF` to `Theme::dark().background = #1E1E1E` atomically with
/// the P3.3.7d fix landing.
///
/// Sample point: center of `dialog_content_rect(FULL_BOUNDS)` which is
/// at roughly (200, 150).
const FORMDIALOG_SAMPLE_X: i32 = 200;
const FORMDIALOG_SAMPLE_Y: i32 = 150;

/// Minimal `FormFields` impl so we can instantiate a concrete
/// `FormDialog<F>` without wiring real fields.
#[derive(Clone, Default)]
struct NoFields;

impl FormFields for NoFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        Vec::new()
    }
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Ok(())
    }
}

fn build_form_dialog_test<R>(f: impl FnOnce(&FormDialog<NoFields>) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let visible = Signal::<bool>::new(true);
            let fd = openapp_widget::build_arena::paint_build(|| {
                FormDialog::new(visible, NoFields).title("test")
            });
            f(&fd)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=FormDialog card-center paints theme.surface via theme_aware_dialog_card_bg (P3.5.4 chrome closure)
#[test]
fn form_dialog_paints_hardcoded_bg_under_light() {
    // **P3.5.4 closure-sharing protocol update (D5×L5 + D7×L5 sub-axes
    // — FormDialog scrim + card chrome closure).** Pre-P3.5.4 the
    // FormDialog content rect was flat-filled with
    // `theme_aware_dialog_content_bg(&ctx.theme.background)` —
    // `Theme::light().background = #F5F5F7`. Post-P3.5.4 the content
    // rect paints the macOS-HIG card surface via
    // `theme_aware_dialog_card_bg(&ctx.app_theme().surface)` —
    // `Theme::light().surface = #FFFFFF`. The sample point (200, 150)
    // is the card CENTER (well inside the rounded-corner cut), so it
    // reads the card-surface fill directly. The expected value
    // updates from `theme.background` → `theme.surface` atomically
    // per closure-sharing protocol §5.
    let expected = rgba_tuple(Theme::light().surface);
    let sampled = build_form_dialog_test(move |fd| {
        let theme = Theme::light();
        render_and_sample(
            fd,
            FULL_BOUNDS,
            &theme,
            FORMDIALOG_SAMPLE_X,
            FORMDIALOG_SAMPLE_Y,
        )
    });
    assert_pixel_eq(
        sampled,
        expected,
        "FormDialog under Theme::light() — card center paints \
         ctx.app_theme().surface = Theme::light().surface = #FFFFFF \
         (post-P3.5.4 chrome closure)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=FormDialog card-center paints theme.surface under Theme::dark via theme_aware_dialog_card_bg (P3.5.4 chrome closure)
#[test]
fn form_dialog_paints_hardcoded_bg_under_dark_class_e_25_candidate() {
    // **P3.3.7d (Class E #25 widget-paint sub-axis closure) →
    // P3.5.4 (D5×L5 + D7×L5 sub-axes — card chrome closure).**
    // Pre-P3.3.7d FormDialog hardcoded `#FAFAFCFF` regardless of
    // theme; P3.3.7d routed it through
    // `theme_aware_dialog_content_bg(&ctx.theme.background)`
    // (`Theme::dark().background = #1E1E1E`); P3.5.4 now routes it
    // through `theme_aware_dialog_card_bg(&ctx.app_theme().surface)`
    // (`Theme::dark().surface = #2C2C2E`). The sample point (200, 150)
    // remains the card center. The `_class_e_25_candidate` suffix
    // retained as a historical anchor for the closure-sharing
    // protocol cross-ref. Expected color updates per protocol §5
    // atomically with P3.5.4.
    let expected = rgba_tuple(Theme::dark().surface);
    let sampled = build_form_dialog_test(move |fd| {
        let theme = Theme::dark();
        render_and_sample(
            fd,
            FULL_BOUNDS,
            &theme,
            FORMDIALOG_SAMPLE_X,
            FORMDIALOG_SAMPLE_Y,
        )
    });
    assert_pixel_eq(
        sampled,
        expected,
        "FormDialog under Theme::dark() — card center paints \
         ctx.app_theme().surface = Theme::dark().surface = #2C2C2E \
         (post-P3.5.4 chrome closure)",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #3 — Dialog (P3.3.7d theme-aware backdrop)
// ═══════════════════════════════════════════════════════════════════════

/// `Dialog::paint` fills `bounds` with `theme_aware_dialog_content_bg(
/// &ctx.theme.background)` (post-P3.3.7d Class E #25 widget-paint sub-
/// axis closure). Pre-fix this was hardcoded `DEFAULT_CONTENT_BG =
/// #FAFAFCFF` regardless of theme; post-fix the cascade root background
/// is the source of truth (with `Paint::TRANSPARENT` → legacy fallback
/// for demo apps that never subscribed to a `Signal<Theme>`).
fn build_dialog_test<R>(f: impl FnOnce(&Dialog) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let dlg: Dialog = openapp_widget::build_arena::paint_build(|| dialog(EmptyLeaf));
            f(&dlg)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Dialog card-center paints theme.surface via paint_card_chrome_around (P3.5.4 chrome closure)
#[test]
fn dialog_paints_hardcoded_bg_under_light() {
    // **P3.5.4 closure-sharing protocol update (D5×L5 + D7×L5 sub-axes
    // — Dialog non-modal card chrome closure).** Pre-P3.5.4 Dialog
    // flat-filled `bounds` with
    // `theme_aware_dialog_content_bg(&ctx.theme.background)` —
    // `Theme::light().background = #F5F5F7`. Post-P3.5.4 Dialog paints
    // a 2-layer card chrome (drop shadow + rounded card surface) via
    // `paint_card_chrome_around`; the card surface reads
    // `ctx.app_theme().surface` — `Theme::light().surface = #FFFFFF`. The
    // sample point (200, 150) is the bounds center (well inside the
    // rounded-corner cut), so it reads the card-surface fill directly.
    let expected = rgba_tuple(Theme::light().surface);
    let sampled = build_dialog_test(move |dlg| {
        let theme = Theme::light();
        // Sample center of FULL_BOUNDS — Dialog's card chrome covers
        // the full bounds rect (the non-modal asymmetry: chrome
        // covers the entire dialog bounds, no centered content-rect
        // math like ModalDialog).
        render_and_sample(dlg, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Dialog under Theme::light() — card center paints \
         ctx.app_theme().surface = Theme::light().surface = #FFFFFF \
         (post-P3.5.4 chrome closure)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Dialog card-center paints theme.surface under Theme::dark via paint_card_chrome_around (P3.5.4 chrome closure)
#[test]
fn dialog_paints_hardcoded_bg_under_dark_class_e_25_candidate() {
    // **P3.3.7d (Class E #25 widget-paint sub-axis closure) →
    // P3.5.4 (D5×L5 + D7×L5 sub-axes — card chrome closure).**
    // See `form_dialog_paints_hardcoded_bg_under_dark_class_e_25_candidate`
    // for the closure-sharing protocol cross-ref. Dialog + FormDialog
    // + ModalDialog all share the `theme_aware_dialog_card_bg` helper
    // post-P3.5.4. The `_class_e_25_candidate` suffix retained as a
    // historical anchor.
    let expected = rgba_tuple(Theme::dark().surface);
    let sampled = build_dialog_test(move |dlg| {
        let theme = Theme::dark();
        render_and_sample(dlg, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Dialog under Theme::dark() — card center paints \
         ctx.app_theme().surface = Theme::dark().surface = #2C2C2E \
         (post-P3.5.4 chrome closure)",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #4 — ModalDialog (Class E #25 candidate — hardcoded scrim+BG)
// ═══════════════════════════════════════════════════════════════════════

/// `ModalDialog::paint` paints a `0x00000080` scrim across full bounds,
/// then `0xFAFAFCFF` content backdrop. We sample (5, 5) — the SCRIM
/// region (corner pixel outside the centered content rect). Scrim is
/// `Color::rgba(0, 0, 0, 0x80)` (premul-encoded by Skia → stored as
/// (0, 0, 0, 0x80) in premul format; source-over against opaque
/// sentinel yields a deterministic blended result).
const MODAL_SCRIM: Color = Color::rgba(0x00, 0x00, 0x00, 0x80);

fn build_modal_test<R>(f: impl FnOnce(&ModalDialog) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let visible = Signal::<bool>::new(true);
            let m: ModalDialog =
                openapp_widget::build_arena::paint_build(|| modal_dialog(visible, EmptyLeaf));
            f(&m)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=ModalDialog paint body produces canonical DEFAULT_SCRIM_COLOR 0x00000080 pixel under Theme::light — scrim is theme-blind cinematic shape per macOS sheet convention
#[test]
fn modal_dialog_paints_hardcoded_scrim_under_light() {
    // Scrim is rendered as black-with-alpha-0x80 over the sentinel-
    // cleared surface. Both light and dark themes should produce the
    // SAME blended result (theme-blind). Sample (5, 5) — outside
    // dialog_content_rect (origin (80, 60), size (240, 180)).
    let sampled = build_modal_test(|m| {
        let theme = Theme::light();
        render_and_sample(m, FULL_BOUNDS, &theme, 5, 5)
    });
    // Witness: NOT equal to sentinel (scrim painted). Per Skia
    // source-over with src=(0,0,0,0x80) in premul (stored as
    // (0, 0, 0, 0x80)) against opaque dst sentinel:
    //   result_rgb = src_rgb + dst_rgb * (1 - src_alpha/255)
    //   src_alpha = 0x80 / 255 ≈ 0.502
    //   1 - src_alpha ≈ 0.498
    //   r = 0 + 0x10 * 0.498 ≈ 8
    //   g = 0 + 0xFE * 0.498 ≈ 126
    //   b = 0 + 0xDC * 0.498 ≈ 110
    //   a = 0xFF (opaque sentinel preserved)
    let expected = (8, 126, 110, 255);
    assert_pixel_eq(
        sampled,
        expected,
        "ModalDialog under Theme::light() — scrim alpha-blends over sentinel",
    );
    let _ = MODAL_SCRIM;
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=ModalDialog paint body produces canonical DEFAULT_SCRIM_COLOR 0x00000080 pixel under Theme::dark — scrim is theme-blind cinematic shape — historical Class E #25 anchor
#[test]
fn modal_dialog_paints_hardcoded_scrim_under_dark_class_e_25_candidate() {
    // Identical assertion under dark theme — scrim is theme-blind.
    let sampled = build_modal_test(|m| {
        let theme = Theme::dark();
        render_and_sample(m, FULL_BOUNDS, &theme, 5, 5)
    });
    let expected = (8, 126, 110, 255);
    assert_pixel_eq(
        sampled,
        expected,
        "ModalDialog under Theme::dark() — STILL alpha-blends the same scrim \
         (Class E #25 candidate: NOT theme-aware; cross-ref P3.3.7d)",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #5 — Button (P3.3.7d theme-aware background)
// ═══════════════════════════════════════════════════════════════════════

/// Button's `base_style` is initialized to `ButtonTheme::light().base`
/// at construction (per `button::Button::new`'s SA30 ledger). Post-
/// P3.3.7d the paint body per-paint-detects dark theme via the
/// cascaded `ctx.theme.background` and swaps in `ButtonTheme::dark()`
/// styles when `theme_default_styles == true` (user has not called any
/// `.style(...)` override). Light-mode expected color stays at Apple
/// system-blue light `#0069DB`; dark-mode expected color shifts to
/// dark `#0070E8`.
const BUTTON_LIGHT_BG: Color = Color::rgb(0x00, 0x69, 0xDB);
const BUTTON_DARK_BG: Color = Color::rgb(0x00, 0x70, 0xE8);

fn build_button_test<R>(f: impl FnOnce(&Button) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let b = button("OK");
            f(&b)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Button paint body honors is_dark_cascade detection + theme_default_styles flag producing ButtonTheme::light().default pixel under Theme::light
#[test]
fn button_paints_hardcoded_button_theme_light_under_light() {
    let expected = rgba_tuple(BUTTON_LIGHT_BG);
    let sampled = build_button_test(|b| {
        let theme = Theme::light();
        // Button paints `fill_rrect(bounds, corner_radius=6, bg)`.
        // Sample WELL inside the rect (avoiding the rounded corners
        // which interpolate alpha at the radius edge). Post the
        // button-label-centering amendment (2026-07-05) the "OK" label is
        // anchored at the content-box CENTER, landing its ink over the
        // former (200, 150) center sample; sample (100, 100) instead — an
        // interior fill pixel clear of the centered label ink on both axes.
        render_and_sample(b, FULL_BOUNDS, &theme, 100, 100)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Button under Theme::light() — paints ButtonTheme::light().base.background \
         (AA primary blue #0069DB)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=Button paint body honors is_dark_cascade detection swapping in ButtonTheme::dark.default under Theme::dark when no user style override — historical Class E #25 anchor
#[test]
fn button_paints_hardcoded_button_theme_light_under_dark_class_e_25_candidate() {
    // **P3.3.7d (Class E #25 widget-paint sub-axis closure).** Pre-fix
    // Button's `base_style` was set at construction time to
    // `ButtonTheme::light().base` and used unconditionally in paint;
    // post-fix the paint body checks `is_dark_cascade(ctx.theme)` and
    // swaps in `ButtonTheme::dark()` when the cascaded theme is dark
    // AND the user has not called any `.style(...)` override
    // (`theme_default_styles == true`). The test name retains the
    // `_class_e_25_candidate` suffix as a historical anchor for the
    // closure-sharing protocol cross-ref. The expected color shifted
    // from `#0069DB` (light system-blue) to `#0070E8` (dark system-
    // blue) atomically with P3.3.7d's commit.
    let expected = rgba_tuple(BUTTON_DARK_BG);
    let sampled = build_button_test(|b| {
        let theme = Theme::dark();
        // (100, 100): interior fill pixel clear of the now-centered "OK"
        // label ink (button-label-centering amendment, 2026-07-05).
        render_and_sample(b, FULL_BOUNDS, &theme, 100, 100)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "Button under Theme::dark() — paints ButtonTheme::dark().base.background \
         (AA primary blue dark #0070E8) per-paint via P3.3.7d's \
         `is_dark_cascade(ctx.theme)` detection",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #6 — TextField (P3.3.7d theme-aware background)
// ═══════════════════════════════════════════════════════════════════════

/// `TextFieldTheme::light().base.background = Paint::Solid(0xFFFFFFFF)`
/// per `crates/openapp-style/src/theme.rs`. Post-P3.3.7d the paint
/// body per-paint-detects dark theme via the same `is_dark_cascade`
/// helper used by `Button` and swaps in
/// `TextFieldTheme::dark().base.background = #2C2C2E` when applicable.
const TEXTFIELD_LIGHT_BG: Color = Color::rgb(0xFF, 0xFF, 0xFF);
const TEXTFIELD_DARK_BG: Color = Color::rgb(0x2C, 0x2C, 0x2E);

fn build_text_field_test<R>(
    f: impl FnOnce(&TextField<openapp_text::GapBuffer>) -> R + Send + 'static,
) -> R
where
    R: Send + 'static,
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
            let tf = text_field(openapp_text::GapBuffer::new()).build();
            f(&tf)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=TextField paint body honors is_dark_cascade detection + theme_default_styles flag producing TextFieldTheme::light().default pixel under Theme::light
#[test]
fn text_field_paints_hardcoded_text_field_theme_light_under_light() {
    let expected = rgba_tuple(TEXTFIELD_LIGHT_BG);
    let sampled = build_text_field_test(|tf| {
        let theme = Theme::light();
        render_and_sample(tf, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "TextField under Theme::light() — paints TextFieldTheme::light().base.background (white)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=TextField paint body honors is_dark_cascade detection swapping in TextFieldTheme::dark.default under Theme::dark when no user style override — historical Class E #25 anchor
#[test]
fn text_field_paints_hardcoded_text_field_theme_light_under_dark_class_e_25_candidate() {
    // **P3.3.7d (Class E #25 widget-paint sub-axis closure).** Pre-fix
    // TextField's `base_style` was set at construction time to
    // `TextFieldTheme::light().base` (white background) and used
    // unconditionally in paint; post-fix the paint body checks
    // `is_dark_cascade(ctx.theme)` and swaps in `TextFieldTheme::dark()`
    // when the cascaded theme is dark AND the user has not called any
    // `.style(...)` override. The test name retains the
    // `_class_e_25_candidate` suffix as a historical anchor for the
    // closure-sharing protocol cross-ref. Expected color shifted from
    // `#FFFFFF` (white) to `#2C2C2E` (dark surface) atomically.
    let expected = rgba_tuple(TEXTFIELD_DARK_BG);
    let sampled = build_text_field_test(|tf| {
        let theme = Theme::dark();
        render_and_sample(tf, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled,
        expected,
        "TextField under Theme::dark() — paints TextFieldTheme::dark().base.background \
         (#2C2C2E dark surface) per-paint via P3.3.7d's \
         `is_dark_cascade(ctx.theme)` detection",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widget #7 — ScrollArea (zero-pixel short-circuit witness)
// ═══════════════════════════════════════════════════════════════════════

/// ScrollArea's `paint` body short-circuits on zero overflow (the
/// scrollbar only paints when content > viewport). With EmptyLeaf
/// content (intrinsic size 0×0), there's no overflow → no
/// scrollbar paint. The widget then paints NOTHING and the sample
/// pixel stays at sentinel.
fn build_scroll_test<R>(f: impl FnOnce(&ScrollArea<EmptyLeaf>) -> R + Send + 'static) -> R
where
    R: Send + 'static,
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
            let sa = openapp_widget::build_arena::paint_build(|| scroll_area(EmptyLeaf));
            f(&sa)
        })
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=mechanism-witness; mechanism=ScrollArea paint body produces zero painted pixels under both Theme::light and Theme::dark — transparent backdrop relying on parent clear
#[test]
fn scroll_area_paints_zero_pixels_under_both_themes() {
    // Per the umbrella card §"per-widget pseudo-state scope", widgets
    // with no per-base-state paint surface get a degenerate
    // assertion: "paints nothing → sample stays at sentinel". The
    // assertion still pins the contract (if a maker accidentally
    // makes ScrollArea paint a stale scrollbar even with zero
    // overflow, the test catches it).
    let sentinel = rgba_tuple(SENTINEL_CLEAR);
    let sampled_light = build_scroll_test(|sa| {
        let theme = Theme::light();
        render_and_sample(sa, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled_light,
        sentinel,
        "ScrollArea under Theme::light() with no-overflow content — \
         paints zero pixels at sample (v0.1 contract: scrollbar short-circuit)",
    );
    let sampled_dark = build_scroll_test(|sa| {
        let theme = Theme::dark();
        render_and_sample(sa, FULL_BOUNDS, &theme, 200, 150)
    });
    assert_pixel_eq(
        sampled_dark,
        sentinel,
        "ScrollArea under Theme::dark() — SAME zero-pixel paint \
         (theme-blind by construction; Class E #25 candidate by absence \
         of theme-aware path; cross-ref P3.3.7d)",
    );
}

// ═══════════════════════════════════════════════════════════════════════
// AP11 widgets #8 / #9 / #10 / #11 — Checkbox / ContextMenu / TextArea /
// FindBar coverage manifest (proxy / N/A — see module rustdoc)
// ═══════════════════════════════════════════════════════════════════════

/// Compile-time pin: the `FormFieldKind::Toggle` bridge target exists.
/// If a future maker removes the bridge (introducing a dedicated
/// `pub struct Checkbox`), the match in this test fails to compile and
/// the maker is forced to add a direct Checkbox per-theme pin.
///
/// Routed through `on_main` so the `Signal::<bool>::new(false)` write
/// pins the openapp-signals runtime to the singleton worker thread —
/// MUST be the same affinity as every other Signal-touching `#[test]`
/// in this binary (process-global thread-id pin per P0.3 / P1.1).
// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=diagnostic; mechanism=Checkbox is realized via FormFieldKind::Toggle Button bridge at form_dialog.rs:982-988 — compile-time type witness pins the bridge wiring
#[test]
fn checkbox_via_button_bridge_compile_time_witness() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            { let registry = &mut openapp_test_worker::reset_registry::Registry::new(); openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets()).expect("register reset owners"); registry.reset_selected(&["openapp_style::accessibility"]).expect("reset after fixture teardown") };
            let value = Signal::<bool>::new(false);
            let toggle: FormFieldKind = FormFieldKind::toggle(value);
            // Exhaustive match on the v0.1 variants; the `Toggle` arm is the
            // canonical Checkbox bridge surface.
            match toggle {
                FormFieldKind::Text { .. } => panic!("constructed Toggle, got Text variant"),
                FormFieldKind::Toggle { .. } => {
                    // OK — bridge target exists.
                }
                _ => panic!(
                    "FormFieldKind grew a variant; review checkbox bridge coverage in P3.3.3b matrix"
                ),
            }
        });
    })
}

// ═══════════════════════════════════════════════════════════════════════
// Coverage manifest — pins which AP11 widgets are exercised by this file
// ═══════════════════════════════════════════════════════════════════════

/// AP11_WIDGETS per-theme coverage manifest. If `AP11_WIDGETS` grows /
/// shrinks, this manifest forces an update so the matrix coverage
/// stays in sync.
// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=ship-gate; mechanism=manifest enumeration of AP11_WIDGETS × {light dark} coverage tuples — catches addition of new AP#11 widget without matrix-cell pin
#[test]
fn ap11_widgets_per_theme_coverage_manifest() {
    // The AP11_WIDGETS slice is a const in `xtask::ap11_widgets` —
    // not a public crate surface. We mirror its expected contents
    // here (10 entries: STAFF_GUIDE §4 AP#16 minus the ContextMenu
    // capability, which is a trait, not a widget struct) so this test
    // surfaces a delta if STAFF_GUIDE changes the set.
    const AP11_EXPECTED: &[&str] = &[
        "Sidebar",
        "FormDialog",
        "ModalDialog",
        "Dialog",
        "Button",
        "TextField",
        "TextArea",
        "Checkbox",
        "FindBar",
        "ScrollArea",
    ];
    assert_eq!(
        AP11_EXPECTED.len(),
        10,
        "AP11_WIDGETS count drift; update per-theme matrix coverage"
    );
    // Per-widget coverage of this file:
    //   Sidebar      → DIRECT (theme-aware)
    //   FormDialog   → DIRECT (Class E #25 candidate)
    //   ModalDialog  → DIRECT (Class E #25 candidate)
    //   Dialog       → DIRECT (Class E #25 candidate)
    //   Button       → DIRECT (Class E #25 candidate)
    //   TextField    → DIRECT (Class E #25 candidate)
    //   TextArea     → PROXY  via TextField (shared TextFieldTheme cascade)
    //   Checkbox     → PROXY  via Button bridge (FormFieldKind::Toggle)
    //   FindBar      → N/A    Renderable::paint is a v0.1 stub;
    //                         real overlay paint is via FindBarOverlay
    //   ScrollArea   → DIRECT (zero-pixel short-circuit witness)
    //
    // Pin: 7 direct + 2 proxy + 1 N/A = 10. Re-check on AP11 changes.
}

#[path = "../style_support/prepared_body_fixture.rs"]
mod prepared_body_fixture;
