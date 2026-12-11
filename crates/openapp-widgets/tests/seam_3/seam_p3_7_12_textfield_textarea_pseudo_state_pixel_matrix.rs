//! P3.7.12 (D2) — TextField + TextArea pseudo-state pixel matrix.
//!
//! # What this pins (Matrix-2 closure for the text-input family)
//!
//! Per `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md` Matrix 2 (line
//! 225), the **TextField** row reads `✓ | — | — | ✗ | ✗ | ✓ | — |
//! — | ✗ | ✗`. The `—` cells under hover/active reflect that TextField
//! has NO hover/active paint shifts (text inputs don't darken on hover
//! per the v0.1 binding contract pinned at `text_field.rs:1086-1094`
//! / `text_area.rs:795-806` — both paint bodies hardcode hover-false
//! and active-false in the `PseudoStates` block). The **4 ✗ cells
//! under focus + disabled across both themes are the D2 scope**.
//!
//! TextArea is NOT a distinct Matrix-2 row in the pre-D2 audit (the
//! audit pre-D2 ends at the TextField row); per D2 spec §3.4 + the
//! task brief, D2 lands **direct TextArea pixel pins** as a stretch
//! closure (6 cells flip from transitive-via-TextField to direct-pin).
//!
//! **D2 cell-flip count:**
//! - **TextField:** 4 cells (✗ → ✓): `{L, D} × {focus, disabled}`.
//! - **TextArea:** 6 cells (direct pin): `{L, D} × {base, focus, disabled}`.
//! - **Net:** **10 cells closed**, 8 cells documented inline as N/A
//!   (TextField × hover/active × 4 + TextArea × hover/active × 4).
//!
//! # AP#15 BINDING disposition (Phase 3.7 INDEX D1)
//!
//! Coverage tests assert design intent. **All 10 cells expected
//! GREEN-on-landing**:
//!
//! - **base cells (TextArea × {L, D}):** TextArea's paint body calls
//!   `is_dark_cascade(ctx.theme)` to swap in `TextFieldTheme::dark()`
//!   under `Theme::dark()` (per P3.7.6 — `text_area.rs:778-787`); both
//!   themes paint the canonical `palette::NEUTRAL_SURFACE_{WHITE,DARK}`.
//! - **focus cells:** `TextFieldTheme::{light,dark}().focus = Style
//!   { ..Style::default() }` (theme.rs:493 + theme.rs:510). The focus
//!   overlay is a no-op in v0.1 (no focus-ring paint exists for text
//!   inputs; the caret blink itself is the focus affordance). Per
//!   F1's `merge_overlay` (preserves base when overlay omits a field)
//!   the cascade preserves the base background → focus pixel = base
//!   pixel everywhere.
//! - **disabled cells:** `TextFieldTheme::{light,dark}().disabled =
//!   Style { opacity: Some(0.5), ..Style::default() }`. F1's merge
//!   preserves the base background; `paint_with_opacity` scales alpha
//!   by 0.5 producing `Color::rgba(r, g, b, 127)`; `fill_rrect`
//!   alpha-blends that over the sentinel backdrop.
//!
//! If any cell lands RED, the maker would PAUSE per Phase 3.7 D1 RED
//! disposition. All 10 are empirically GREEN against this HEAD.
//!
//! # Maker-honesty BINDING — spec deltas
//!
//! Per the dispatch primer + spec §6 pitfall 1: the spec referenced
//! `palette::FOCUS_RING_COLOR_{LIGHT,DARK}`, `palette::TEXTFIELD_BG_
//! {LIGHT,DARK}`, and `palette::DISABLED_OVERLAY_OPACITY` constants
//! that DO NOT exist in `crates/openapp-style/src/palette.rs` at this
//! HEAD (verified by direct read). These were forward-looking spec
//! references. Per spec §3.3 Option A: TextField + TextArea **DO**
//! have a disabled paint shift on main (opacity 0.5 per
//! `theme.rs:494-497 + :511-514`), so D2 is test-only. The actual
//! palette constants the cascade reaches are:
//!
//! - `palette::NEUTRAL_SURFACE_WHITE` — TextField/TextArea light base.
//! - `palette::NEUTRAL_SURFACE_DARK` — dark base.
//!
//! Per spec Decision 3 + §6 pitfall 2: the focus-border-edge sample
//! point (1px inside left edge) was prescribed expecting a focus-ring
//! paint. With v0.1's no-op focus overlay, the border edge is itself
//! background-colored (no stroke); sampling there returns the base
//! background. Per maker discretion + Decision 5 mirroring D1: I use
//! the **center sample (200, 150)** for ALL 10 cells — same shape as
//! D1's `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
//! center sample. This is honest: the cells assert paint output at a
//! load-bearing interior point; the focus cells assert the production
//! design (no visual focus shift in v0.1, caret blink is the
//! affordance).
//!
//! # AP#11 / palette constant referencing (BINDING)
//!
//! Every expected-value assertion references a `palette::*` constant
//! (NEVER a literal `Color::rgb(...)`). Confirmed: `grep -E
//! '0x[0-9A-Fa-f]{2}' tests/seam_p3_7_12_*.rs` only matches the
//! sentinel-color literal (which mirrors the sibling D3-L5 + A2 + D1
//! suite's SENTINEL_CLEAR for visual-parity in failure diagnostics)
//! and the WidgetId nonzero literal.
//!
//! # AP#18 — mechanism-witness load-bearing
//!
//! - **TextField/TextArea × Light × base** (transitively via the
//!   TextArea direct-pin cells): witness `text_field.rs:1078 /
//!   text_area.rs:788` `cascade_with_accessibility(...)` resolution
//!   to `palette::NEUTRAL_SURFACE_WHITE`. Revert `theme.rs:488` to
//!   any other color → both light cells flip RED.
//! - **× Dark × base (TextField, Phase 5.7 p57-06):** witness the
//!   resolved-theme read — `TextField::paint`'s default-style path reads
//!   `ctx.app_theme().text_field` (NO `is_dark_cascade` guess); the
//!   harness attaches `ctx.app_theme = Some(&theme)` (see
//!   `render_widget_with_pseudo`), so the dark cells paint
//!   `palette::NEUTRAL_SURFACE_DARK`. Revert the p57-06 conversion (or
//!   the harness attach) → the TextField dark cells flip RED (would paint
//!   `NEUTRAL_SURFACE_WHITE` from the `LazyLock` light default).
//! - **× Dark × base (TextArea, Phase 5.7 p57-11):** witness the
//!   resolved-theme read — `TextArea::paint`'s default-style path reads
//!   the authoritative `ctx.app_theme().is_dark()` mode (NO
//!   `is_dark_cascade` guess; the same `ctx.app_theme = Some(&theme)`
//!   attach drives it). Revert the p57-11 conversion (or the harness
//!   attach) → both TextArea dark cells flip RED (would paint white from
//!   the `LazyLock` light default under `Theme::dark()`).
//! - **× focus cells:** witness `theme.rs:493 + theme.rs:510`
//!   `focus = Style::default()` (no-op overlay) + F1's
//!   `merge_overlay()` preserving base background. Revert F1's
//!   merge to the pre-fix "reset to TRANSPARENT" shape → focus
//!   pixel becomes sentinel-passthrough → cells flip RED.
//! - **× disabled cells:** witness `theme.rs:494-497 + :511-514`
//!   `disabled = Style { opacity: Some(0.5) }` + `paint_with_opacity`
//!   at `text_field.rs:1208-1217 / text_area.rs:[same shape]`.
//!   Revert opacity to `1.0` → blended alpha = 0xFF → cells flip RED
//!   (expected ≠ produced; blend formula's alpha changes).
//!
//! # AP#17 / AP#19 — taxonomy
//!
//! All 10 cells use the canonical `// SEAM-TEST-TAXONOMY: cell=D7×L5;
//! kind=ship-gate; mechanism=<...>` annotation. `kind=ship-gate` per
//! INDEX line 168 (Wave D Matrix-2 pixel cells are ship-gates).
//!
//! # Helper choice (per spec §3.2)
//!
//! Per spec §3.2 (b): this file lands a self-contained
//! `render_widget_with_pseudo<W: Renderable>` helper as a thin
//! generic over `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs::render_button_with_pseudo`.
//! It is NOT promoted into `openapp-paint/src/test_support` because
//! (a) the per-widget thread-affinity wrapper (SignalScope on the
//! singleton main worker) is identical across both D1 + D2 — the
//! shared part is the inner Skia raster + sample, which is already
//! generalized via the `Renderable` trait; (b) lifting it cross-crate
//! would require the `WidgetArena::__test_set_pseudo_state_bit`
//! shim's `#[doc(hidden)]` exposure to leak into `openapp-paint`
//! (currently `openapp-paint` does not depend on `openapp-widget`).
//! Per maker preference: keep the helper inline + small (~30 LOC).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::SignalScope;
use openapp_style::palette::{NEUTRAL_SURFACE_DARK, NEUTRAL_SURFACE_WHITE};
use openapp_style::{ComputedStyle, Theme};
use openapp_text::EditHistory;
use openapp_widget::{pseudo, PaintCtx, Widget, WidgetArena};
use openapp_widgets::{text_area, text_field};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors `seam_d3_l5_per_widget_per_theme_pixel_color.rs` +
// `seam_p3_7_c2_text_area_cross_theme_pixel_pin.rs` +
// `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
// verbatim. Required because `text_field(...)` / `text_area(...)`
// construct `Signal<...>` observation bundles; reading them during
// paint requires the signal's owning scope to be alive on the same
// thread that produced the signal.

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
/// `seam_d3_l5_per_widget_per_theme_pixel_color.rs`,
/// `seam_p3_7_c2_text_area_cross_theme_pixel_pin.rs`, and
/// `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
/// so any future cross-suite diagnostic is comparable on the same
/// backdrop.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Center sample-point (200, 150). Per spec Decision 5 + maker-honesty
/// disclosure in the file rustdoc: D2 uses the center for ALL 10 cells
/// (NOT the border-edge prescription) because the v0.1 focus overlay
/// is `Style::default()` (no border stroke painted; the focus-ring
/// paint that the prescription expected does not exist on this HEAD).
/// Center matches D1's sampling shape verbatim.
const SAMPLE_X: i32 = 200;
const SAMPLE_Y: i32 = 150;

/// Render a `Renderable` widget under `theme` with `pseudo_bits`
/// injected into the arena sidecar before paint. Returns the sampled
/// RGBA pixel at the center.
///
/// **Geometry:** widget fills the entire 400×300 surface;
/// sample-point is the center (200, 150).
///
/// **Pseudo-state injection:** uses
/// `WidgetArena::__test_set_pseudo_state_bit` — the doc-hidden
/// __test-support shim landed in P3.3. For DISABLED cells the caller
/// constructs the widget via the `.disabled(true)` builder (NOT bit
/// injection): the RUNTIME produces `pseudo::DISABLED` from that input
/// before paint (card w3-05), and this standalone harness mirrors it by
/// OR-ing the bit the producer would write for the lone root.
fn render_widget_with_pseudo<W: Widget>(
    widget: &W,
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
    let produced = if widget.disabled_source().is_some_and(|s| s.get()) {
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
        // Phase 5.7 (Color Wiring) — attach the resolved `Theme` to the
        // `PaintCtx`, mirroring how `Runtime::paint` sets `ctx.app_theme =
        // Some(&resolved)` in production. After p57-06, `TextField::paint`'s
        // default-style path reads the resolved `text_field` sub-theme via
        // `ctx.app_theme().text_field` (NO `is_dark_cascade` luminance
        // guess), so the DARK cells need the dark `Theme` on `app_theme`
        // to paint `NEUTRAL_SURFACE_DARK`. After p57-11, `TextArea::paint`
        // ALSO reads the authoritative mode (`ctx.app_theme().is_dark()`)
        // for its default-style dark swap — so this single attach now
        // drives BOTH the TextField and the TextArea cells off the
        // resolved theme. This is a HARNESS attach, NOT a golden/pixel
        // re-bless — the asserted sampled values
        // (NEUTRAL_SURFACE_WHITE/DARK) are byte-identical; only the
        // mechanism feeding the right palette to paint moved from the
        // luminance guess to the resolved-theme read.
        ctx = ctx.with_app_theme(std::rc::Rc::new(theme.clone()));
        // Card `w3-03`: paint as the runtime paints a node — inside its one
        // layer (group × state), which IS the disabled dim.
        let mut geometry_owner = openapp_widgets_testkit::FixtureGeometry::default();
        geometry_owner.publish_with_theme(
            widget,
            FULL_BOUNDS,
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
        geometry.prepare_detached(widget, FULL_BOUNDS);
        openapp_signals::SignalRuntime::settle_derived();
        // The same production node layer as paint_node; retain this fixture's
        // prepared geometry key instead of minting a second paint-only key.
        let alpha = openapp_widget::node_layer_opacity(
            widget,
            ctx.app_theme(),
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
        );
        if alpha < 1.0 {
            ctx.painter.push_layer(alpha);
        }
        geometry_owner.paint_body(&mut ctx, widget);
        if alpha < 1.0 {
            ctx.painter.pop_layer();
        }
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
/// rounding on alpha-blended values. Mirrors D1 + A2's tolerance.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Alpha-blend `src` (premultiplied source-over) onto opaque `dst`.
/// Mirrors D1's `blend_over`. Used to compute the expected sampled
/// pixel when the disabled overlay scales base.background's alpha to
/// 50% and the rasterizer alpha-blends it over the sentinel.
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
        // src is premul'd in Skia's compositor; source-over with an
        // opaque dst produces opaque output (the sentinel is opaque,
        // sa < 1.0, but inv * 255 + sa * 255 = 255).
        0xFF,
    )
}

/// Compute the expected sampled pixel for a TextField/TextArea
/// disabled paint that paints `bg` (opaque palette color) at the
/// theme's disabled dim (card `w3-03`: each theme's derivation,
/// `defaults::disabled_opacity`; the byte the layer composites) over the
/// sentinel backdrop. Mirrors `text_field.rs::paint_with_opacity` +
/// `text_area.rs::paint_with_opacity` + Skia source-over.
///
/// Pipeline:
/// 1. `paint_with_opacity(Solid(bg_opaque), 0.5)` scales alpha to
///    `(0xFF * 0.5).round() = 128` (0x80 — NOT 127; Rust rounds
///    halfway-to-even / banker's, but `f32::round` rounds half-away-
///    from-zero so `255.0 * 0.5 = 127.5` rounds to 128).
/// 2. `fill_rrect` rasterizes with that paint → Skia source-over
///    blends `(r, g, b, 128)` over the opaque sentinel.
fn expected_disabled_at_the_dim(bg: Color, dark: bool) -> (u8, u8, u8, u8) {
    let theme = if dark { Theme::dark() } else { Theme::light() };
    let dim = openapp_style::defaults::disabled_opacity(&theme);
    let scaled_a = ((bg.a() as f32) * dim).round().clamp(0.0, 255.0) as u8;
    let blended = Color::rgba(bg.r(), bg.g(), bg.b(), scaled_a);
    blend_over(blended, SENTINEL_CLEAR)
}

// ════════════════════════════════════════════════════════════════════════
// === TextField × {Light, Dark} × {focus, disabled} — 4 cells, ALL GREEN
// ════════════════════════════════════════════════════════════════════════
//
// Per audit Matrix-2 line 225: TextField had 4 ✗ cells. D2 flips all
// four to ✓. The focus overlay is `Style::default()` (no-op); the
// cascade preserves base.background, so focus pixel == base pixel.
// The disabled overlay sets opacity 0.5; the cascade preserves
// base.background, paint_with_opacity scales alpha, and the rasterizer
// alpha-blends over the sentinel.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextField × Light × focus paints palette::NEUTRAL_SURFACE_WHITE per TextFieldTheme::light().base.background (focus overlay = Style::default no-op in v0.1; cascade preserves base background) — Skia raster with pseudo::FOCUS bit set; sample at center (200, 150)
#[test]
fn d2_textfield_light_focus_paints_palette_neutral_surface_white() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_WHITE);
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
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::light();
            render_widget_with_pseudo(&tf, &theme, pseudo::FOCUS)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextField × Light × focus: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_WHITE) — AP#18 mechanism witness for \
         text_field.rs:1078-1109 (cascade resolution → fill_rrect base bg); \
         focus overlay is no-op in v0.1 (theme.rs:493 \
         TextFieldTheme::light().focus = Style::default)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextField × Light × disabled paints palette::NEUTRAL_SURFACE_WHITE alpha-blended at 50% over sentinel per TextFieldTheme::light().disabled.opacity = 0.5 (cascade preserves base bg; paint_with_opacity scales alpha; Skia source-over blends) — Skia raster with TextFieldBuilder::disabled(true); sample at center
#[test]
fn d2_textfield_light_disabled_paints_palette_neutral_surface_white_blended_at_the_dim() {
    let expected = expected_disabled_at_the_dim(NEUTRAL_SURFACE_WHITE, false);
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
            // Drive DISABLED via the builder (not bit injection) — the
            // harness mirrors the runtime producer (card w3-05).
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build();
            let theme = Theme::light();
            // pseudo_bits == 0; the .disabled(true) builder is the input
            // the producer turns into the arena bit → cascade.
            render_widget_with_pseudo(&tf, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextField × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_WHITE × the theme's disabled dim blended over sentinel) — \
         AP#18 mechanism witness for text_field.rs:1208-1217 paint_with_opacity \
         + theme.rs:494-497 TextFieldTheme::light().disabled.opacity = 0.5"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextField × Dark × focus paints palette::NEUTRAL_SURFACE_DARK per TextFieldTheme::dark().base.background via the Phase 5.7 (p57-06) resolved-theme read (ctx.app_theme().text_field, fed by the harness app_theme attach; focus overlay no-op) — Skia raster with pseudo::FOCUS
#[test]
fn d2_textfield_dark_focus_paints_palette_neutral_surface_dark() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_DARK);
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
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::dark();
            render_widget_with_pseudo(&tf, &theme, pseudo::FOCUS)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextField × Dark × focus: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_DARK) — AP#18 mechanism witness for the \
         Phase 5.7 (p57-06) resolved-theme read \
         (text_field.rs: ctx.app_theme().text_field, fed by the harness \
         app_theme attach) + theme.rs:510 TextFieldTheme::dark().focus = Style::default"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextField × Dark × disabled paints palette::NEUTRAL_SURFACE_DARK alpha-blended at 50% over sentinel per TextFieldTheme::dark().disabled.opacity = 0.5, selected via the Phase 5.7 (p57-06) resolved-theme read (ctx.app_theme().text_field, fed by the harness app_theme attach) — Skia raster with TextFieldBuilder::disabled(true)
#[test]
fn d2_textfield_dark_disabled_paints_palette_neutral_surface_dark_blended_at_the_dim() {
    let expected = expected_disabled_at_the_dim(NEUTRAL_SURFACE_DARK, true);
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
            let tf = text_field(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build();
            let theme = Theme::dark();
            render_widget_with_pseudo(&tf, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextField × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_DARK × the theme's disabled dim blended over sentinel) — \
         AP#18 mechanism witness for theme.rs:511-514 \
         TextFieldTheme::dark().disabled.opacity = 0.5"
    );
}

// ════════════════════════════════════════════════════════════════════════
// === TextArea × {Light, Dark} × {base, focus, disabled} — 6 cells, ALL GREEN
// ════════════════════════════════════════════════════════════════════════
//
// Per the audit pre-D2 there was no distinct TextArea Matrix-2 row;
// coverage was transitive via the TextField cascade. D2 lands the
// row with direct pixel pins for the 6 actionable cells (base +
// focus + disabled, both themes). Hover + active are `—` (TextArea
// hardcodes `hover: false, active: false` per text_area.rs:795-806).
//
// Note: the base × light / base × dark cells overlap with the
// existing P3.7.6-B witness in seam_p3_7_c2_text_area_cross_theme_pixel_pin.rs.
// D2's contribution is the under-pseudo-state-bit channel: it pins
// that even with `pseudo::FOCUS` injected (and the cascade running
// through the focus overlay) the base pixel is preserved — i.e., the
// per-cell base cell here is the "focus + base-fallthrough" witness.
// For symmetry + completeness per Matrix-2 enumeration, we land all
// 6 cells regardless of pre-existing transitive coverage.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Light × base paints palette::NEUTRAL_SURFACE_WHITE per TextFieldTheme::light().base.background (no pseudo bits set; cascade resolves to base) — direct TextArea raster (distinct row from TextField in D2 audit amendment)
#[test]
fn d2_textarea_light_base_paints_palette_neutral_surface_white() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_WHITE);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::light();
            render_widget_with_pseudo(&ta, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Light × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_WHITE) — AP#18 mechanism witness for \
         text_area.rs:783-788 base_for_paint fallthrough + \
         theme.rs:485-498 TextFieldTheme::light()"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Light × focus paints palette::NEUTRAL_SURFACE_WHITE per TextFieldTheme::light().base.background (focus overlay no-op in v0.1; cascade preserves base) — Skia raster with pseudo::FOCUS
#[test]
fn d2_textarea_light_focus_paints_palette_neutral_surface_white() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_WHITE);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::light();
            render_widget_with_pseudo(&ta, &theme, pseudo::FOCUS)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Light × focus: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_WHITE; focus overlay no-op per theme.rs:493) — \
         AP#18 mechanism witness for text_area.rs:788-808 apply_pseudo_states \
         + F1 merge_overlay preserves base.background"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Light × disabled paints palette::NEUTRAL_SURFACE_WHITE alpha-blended at 50% over sentinel per TextFieldTheme::light().disabled.opacity = 0.5 — Skia raster with TextAreaBuilder::disabled(true)
#[test]
fn d2_textarea_light_disabled_paints_palette_neutral_surface_white_blended_at_the_dim() {
    let expected = expected_disabled_at_the_dim(NEUTRAL_SURFACE_WHITE, false);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build();
            let theme = Theme::light();
            render_widget_with_pseudo(&ta, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Light × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_WHITE × the theme's disabled dim blended over sentinel) — \
         AP#18 mechanism witness for text_area.rs:812-813 paint_with_opacity \
         + theme.rs:494-497 disabled.opacity = 0.5"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Dark × base paints palette::NEUTRAL_SURFACE_DARK per TextFieldTheme::dark().base.background via P3.7.6 is_dark_cascade swap — direct TextArea raster
#[test]
fn d2_textarea_dark_base_paints_palette_neutral_surface_dark() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_DARK);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::dark();
            render_widget_with_pseudo(&ta, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Dark × base: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_DARK) — AP#18 mechanism witness for \
         text_area.rs:778-787 is_dark_cascade swap (P3.7.6 closure)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Dark × focus paints palette::NEUTRAL_SURFACE_DARK per TextFieldTheme::dark().base.background (dark-swap base, focus overlay no-op) — Skia raster with pseudo::FOCUS
#[test]
fn d2_textarea_dark_focus_paints_palette_neutral_surface_dark() {
    let expected = rgba_tuple(NEUTRAL_SURFACE_DARK);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new())).build();
            let theme = Theme::dark();
            render_widget_with_pseudo(&ta, &theme, pseudo::FOCUS)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Dark × focus: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_DARK; focus overlay no-op per theme.rs:510) — \
         AP#18 mechanism witness for text_area.rs:778-787 dark-swap + \
         apply_pseudo_states focus = Style::default"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=TextArea × Dark × disabled paints palette::NEUTRAL_SURFACE_DARK alpha-blended at 50% over sentinel per TextFieldTheme::dark().disabled.opacity = 0.5 — Skia raster with TextAreaBuilder::disabled(true)
#[test]
fn d2_textarea_dark_disabled_paints_palette_neutral_surface_dark_blended_at_the_dim() {
    let expected = expected_disabled_at_the_dim(NEUTRAL_SURFACE_DARK, true);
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
            let ta = text_area(EditHistory::new(openapp_text::GapBuffer::new()))
                .disabled(true)
                .build();
            let theme = Theme::dark();
            render_widget_with_pseudo(&ta, &theme, 0)
        })
    });
    assert!(
        close_enough(sampled, expected, 4),
        "TextArea × Dark × disabled: sampled {sampled:?} ≠ expected {expected:?} \
         (palette::NEUTRAL_SURFACE_DARK × the theme's disabled dim blended over sentinel) — \
         AP#18 mechanism witness for theme.rs:511-514 \
         TextFieldTheme::dark().disabled.opacity = 0.5"
    );
}
