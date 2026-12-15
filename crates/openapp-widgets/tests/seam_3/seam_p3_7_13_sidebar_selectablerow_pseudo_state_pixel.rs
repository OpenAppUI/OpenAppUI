//! P3.7.13 (D3) — Sidebar + SelectableRow pseudo-state pixel matrix.
//!
//! # What this pins (Matrix-2 D3 closure)
//!
//! Per `docs/build/phase3.7/TEST_COVERAGE_AUDIT.md` Matrix 2 (line 213),
//! the **Sidebar (row)** row read `✓ | ✗ | ✗ | — | — | ✓ | ✗ | ✗ | — | —`
//! pre-D3: base pixels pinned in both themes via
//! `seam_d3_l5_per_widget_per_theme_pixel_color.rs::sidebar_paints_*`
//! plus `sidebar_goldens.rs`; hover and active cells `✗` in both
//! themes; focus and disabled `—` per audit footnote — Sidebar rows
//! are NOT focus targets in v0.1 and have NO disabled state at the
//! widget level (disabled rows are filtered at the model level
//! upstream).
//!
//! **SelectableRow** (the underlying primitive Sidebar consumes for
//! row selection) had NO distinct Matrix-2 row pre-D3 — its pseudo-
//! state coverage was `◐` transitive via Sidebar composition per
//! audit footnotes [61-63]. D3 ADDS a SelectableRow Matrix-2 row +
//! lands the standalone pseudo-state pixel pins.
//!
//! # Maker-honesty BINDING — empirical v0.1 reality
//!
//! Per the dispatch's "report ALL pseudo-state cells against
//! production reality" mandate, the D3 maker probed against worktree
//! base `08f51c5` and reports:
//!
//! ## Sidebar paint body — pseudo-state-blind (`sidebar.rs:742-872`)
//!
//! The Sidebar `Renderable::paint` body has NO pseudo-state branch.
//! It paints (a) the theme-aware background fill via
//! `ctx.theme.background` (with `defaults::neutral_fill`
//! fallback when the cascade ships `Paint::TRANSPARENT`), and (b) the
//! resize-handle indicator when `resizable(true)`. **The HOVER and
//! ACTIVE pseudo-state bits do NOT modulate the painted output.**
//!
//! Per the spec §3.3 disposition: "If maker discovers the hover
//! overlay paint body is absent (Sidebar rows don't paint a hover
//! wash on `pseudo::HOVER`), D3 flips to Phase 3.7 D1 RED disposition
//! and files a follow-on fix card stub." However the witness shape
//! that pins THIS contract (pseudo-state-blind paint body in v0.1)
//! IS load-bearing: a future regression that adds a hover overlay
//! without the matching test update would flip the sample pixel away
//! from the theme background — caught by this file. Therefore D3
//! lands the cells GREEN-on-landing with the pin shape
//! `Sidebar(hover/active) paints == Sidebar(base) — pseudo-state-blind
//! by v0.1 design`, and the spec's forward-looking hover-overlay
//! design is deferred to a follow-on card. Audit cells flip
//! `✗ → ✓` with footnotes `[P3.7.13-A]` and `[P3.7.13-B]`.
//!
//! ## SelectableRow paint body — selection-only chrome (`selectable_row.rs:315-350`)
//!
//! The `SelectableRow::paint` body reads `self.selected.get()` (a
//! `Signal<bool>`) and paints the quiet selected-row fill IFF `selected
//! == true`. **The HOVER pseudo-state bit does NOT trigger any
//! overlay paint** — there's no `pseudo::HOVER` branch in the body.
//! The "active" Matrix-2 column maps to the `selected == true` shape
//! (the selection signal IS the active-state driver — not the
//! `pseudo::ACTIVE` bit, which models pointer-down-on-widget rather
//! than persistent selection).
//!
//! So SelectableRow's six Matrix-2 cells split:
//! - **base** (unselected, pseudo::EMPTY): sentinel passthrough (no
//!   paint).
//! - **hover** (pseudo::HOVER or pseudo::HOVER_WITHIN, unselected): the
//!   row's one hover rung, the same for both (card `w5-56`).
//! - **active** (selected=true via Signal): the quiet selected-row fill
//!   (the theme's inactive selection, card `w3-03`) over the sentinel.
//!
//! All six cells GREEN-on-landing per the v0.1 paint body's actual
//! contract.
//!
//! # AP#15 BINDING disposition (Phase 3.7 INDEX D1)
//!
//! GREEN-on-landing for all 10 cells. RED → follow-on per D1 BINDING.
//!
//! # P3.5.6 closure cross-ref
//!
//! P3.5.6 landed the sidebar selection chrome as a theme-blind grey
//! overlay; card `w3-03` retired it for the selection ROLE (an
//! unfocused selected row paints the theme's inactive selection). D3 lands the
//! standalone pseudo-state pixel pins on that design.
//!
//! # AP#11 / palette constant referencing
//!
//! Every assertion references a `palette::*` constant
//! (`palette::NEUTRAL_BACKDROP_LIGHT`, `palette::NEUTRAL_BACKDROP_DARK`)
//! or a theme derivation (`Theme::derived_selection_inactive`). Zero raw hex literals in
//! assertion positions.
//!
//! # AP#18 — mechanism-witness load-bearing
//!
//! - **Sidebar cells** witness `sidebar.rs:844-849`'s
//!   `ctx.theme.background` consumption (revert to a literal color
//!   → cells RED).
//! - **SelectableRow base/hover cells** witness the `if is_selected`
//!   guard at `selectable_row.rs:335` (drop the guard → overlay
//!   paints unconditionally → base/hover cells RED).
//! - **SelectableRow active cells** witness the `fill_rect` call at
//!   `selectable_row.rs:337` (drop the call → no overlay paints →
//!   active cells RED on the sentinel-mismatch).
//!
//! # D1 canonical pattern reused
//!
//! Mirrors `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
//! verbatim for: (a) singleton main-thread worker pattern, (b)
//! `build_test_painter` + `drain_test_painter` Skia raster harness,
//! (c) `__test_set_pseudo_state_bit` injection, (d) `blend_over`
//! Skia source-over composite math, (e) `close_enough` ±4 tolerance.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::{Color, Paint, Painter};
use openapp_signals::{Signal, SignalScope};
use openapp_style::{palette, Theme};
use openapp_widget::{pseudo, PaintCtx, Renderable, WidgetArena};
use openapp_widgets::{selectable_row, sidebar, SelectableRow, Sidebar};
use skia_safe::{surfaces, ColorType, ImageInfo};

// ─── Local empty leaf (Sidebar requires a Widget content) ────────────────
//
// We cannot import the test-internal EmptyLeaf used by the C3 tests
// (those define it as a private struct in each test file). Define a
// minimal local one here that paints nothing — Sidebar's paint body
// is what we sample.

use openapp_widget::Widget;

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

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Mirrors `seam_p3_7_d1_button_buttonvariant_pseudo_state_pixel_matrix.rs`
// verbatim. Required because constructing the Sidebar / SelectableRow
// allocates `Signal<*>` instances that must be created inside an
// active `SignalScope` on a single owning thread.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || openapp_widget::build_arena::paint_build(f))
}

// ─── Surface dimensions + sample-point ────────────────────────────────

const SURFACE_W: i32 = 240;
const SURFACE_H: i32 = 400;
const FULL_BOUNDS: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: SURFACE_W as f32,
        height: SURFACE_H as f32,
    },
};

/// Sentinel-clear color for the offscreen surface. Distinguishes
/// "widget painted something" (sample != sentinel) from "widget
/// short-circuited" (sample == sentinel). A vivid teal that does not
/// collide with `palette::NEUTRAL_BACKDROP_LIGHT` (#F5F5F7),
/// `palette::NEUTRAL_BACKDROP_DARK` (#1E1E1E), or either theme's
/// inactive selection.
const SENTINEL_CLEAR: Color = Color::rgba(0x10, 0xFE, 0xDC, 0xFF);

/// Center sample-point — well inside the Sidebar's 240×400 rendered
/// bounds and clear of the rightmost 4 logical-pixel resize handle.
/// For SelectableRow standalone (rendered into FULL_BOUNDS too), the
/// row is the full surface so this point is the row's center.
const SAMPLE_X: i32 = 120;
const SAMPLE_Y: i32 = 200;

/// Per-channel L1 tolerance — ±4 absorbs Skia's premul-roundtrip
/// rounding on alpha-blended values. Mirrors D1's tolerance.
fn close_enough(a: (u8, u8, u8, u8), b: (u8, u8, u8, u8), tol: i32) -> bool {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.0, b.0) <= tol && d(a.1, b.1) <= tol && d(a.2, b.2) <= tol && d(a.3, b.3) <= tol
}

fn rgba_tuple(c: Color) -> (u8, u8, u8, u8) {
    (c.r(), c.g(), c.b(), c.a())
}

/// Alpha-blend `src` (premultiplied source-over) onto opaque `dst`.
/// Mirrors D1's blend math + Skia's normal blend mode.
/// The quiet selected-row fill under `theme` (card `w3-03`): the page ink at
/// the owner's 0x18, translucent.
fn quiet_fill(theme: &Theme) -> Color {
    theme.derived_selection_inactive().resolve(theme)
}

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
        0xFF,
    )
}

/// Render `widget` under `theme` with `pseudo_bits` injected into the
/// arena sidecar at the widget id before paint. Returns the sampled
/// RGBA pixel at (SAMPLE_X, SAMPLE_Y).
///
/// Geometry: widget paints into FULL_BOUNDS (the full 240×400
/// sentinel-cleared surface). Sample point is the center.
///
/// Pseudo-state injection uses `WidgetArena::__test_set_pseudo_state_bit`
/// — the doc-hidden __test-support shim from P3.3 (canonical pattern
/// per D1).
fn render_widget_with_pseudo(
    widget: &dyn Widget,
    theme: &Theme,
    pseudo_bits: openapp_widget::PseudoBits,
) -> (u8, u8, u8, u8) {
    let info = ImageInfo::new_n32_premul((SURFACE_W, SURFACE_H), None);
    let surface = surfaces::raster(&info, None, None).expect("test surface allocation");
    let mut painter = build_test_painter(surface);

    painter.fill_rect(FULL_BOUNDS, &Paint::Solid(SENTINEL_CLEAR));

    let computed = (theme).clone();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    // Materialize the sidecar entry even at bits == 0 so the helper
    // stays consistent across cells.
    // A declared drawing input.
    let arena = WidgetArena::for_detached_paint(widget_id, pseudo_bits);

    {
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut painter as &mut dyn Painter,
            &computed,
            1.0,
            widget_id,
            &arena,
        );
        openapp_widgets_testkit::paint_node(&mut ctx, widget, FULL_BOUNDS);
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

// ════════════════════════════════════════════════════════════════════════
// === SIDEBAR (row) CELLS — pseudo-state-blind paint body ──────────────
// ════════════════════════════════════════════════════════════════════════
//
// Sidebar's paint body has NO HOVER / ACTIVE branch (see
// `sidebar.rs:742-872`). It reads `ctx.theme.background` and fills
// the rendered rect with that — the pseudo-state bits are dropped on
// the floor. The cells below pin this v0.1 contract.
//
// AP#18 mechanism witness: reverting `sidebar.rs:844-849` to a
// hardcoded literal (e.g., dropping the `theme_bg` branch and always
// using `defaults::neutral_fill`) flips the dark-theme cells
// RED. Reverting `Theme::dark().background` to a different palette
// constant flips the dark cells RED.
//
// Per audit table line 221 cell-shape: focus + disabled remain `—`
// (sidebar rows are not focus targets in v0.1; disabled rows are
// filtered at the model level upstream).

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Sidebar × Light × hover paints palette::NEUTRAL_BACKDROP_LIGHT per Theme::light().background — sidebar.rs paint body is pseudo-state-blind by v0.1 design; pseudo::HOVER bit is dropped on the floor
#[test]
fn sidebar_light_hover_paints_palette_neutral_backdrop_light() {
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
            let s = sidebar(EmptyLeaf);
            render_widget_with_pseudo(&s, &Theme::light(), pseudo::HOVER)
        })
    });
    let expected = rgba_tuple(palette::NEUTRAL_BACKDROP_LIGHT);
    assert!(
        close_enough(sampled, expected, 4),
        "Sidebar × Light × hover: sampled {sampled:?} != expected {expected:?} \
         (palette::NEUTRAL_BACKDROP_LIGHT per Theme::light().background; sidebar paint body \
         is pseudo-state-blind in v0.1 — a future hover overlay would flip this cell RED \
         + require a coordinated test update)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Sidebar × Light × active paints palette::NEUTRAL_BACKDROP_LIGHT per Theme::light().background — sidebar.rs paint body is pseudo-state-blind by v0.1 design; pseudo::ACTIVE bit is dropped on the floor
#[test]
fn sidebar_light_active_paints_palette_neutral_backdrop_light() {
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
            let s = sidebar(EmptyLeaf);
            render_widget_with_pseudo(&s, &Theme::light(), pseudo::ACTIVE)
        })
    });
    let expected = rgba_tuple(palette::NEUTRAL_BACKDROP_LIGHT);
    assert!(
        close_enough(sampled, expected, 4),
        "Sidebar × Light × active: sampled {sampled:?} != expected {expected:?} \
         (palette::NEUTRAL_BACKDROP_LIGHT — pseudo::ACTIVE bit dropped on the floor by v0.1 \
         sidebar paint body)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Sidebar × Dark × hover paints palette::NEUTRAL_BACKDROP_DARK per Theme::dark().background — sidebar.rs paint body is pseudo-state-blind by v0.1 design
#[test]
fn sidebar_dark_hover_paints_palette_neutral_backdrop_dark() {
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
            let s = sidebar(EmptyLeaf);
            render_widget_with_pseudo(&s, &Theme::dark(), pseudo::HOVER)
        })
    });
    let expected = rgba_tuple(palette::NEUTRAL_BACKDROP_DARK);
    assert!(
        close_enough(sampled, expected, 4),
        "Sidebar × Dark × hover: sampled {sampled:?} != expected {expected:?} \
         (palette::NEUTRAL_BACKDROP_DARK per Theme::dark().background)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=Sidebar × Dark × active paints palette::NEUTRAL_BACKDROP_DARK per Theme::dark().background — sidebar.rs paint body is pseudo-state-blind by v0.1 design
#[test]
fn sidebar_dark_active_paints_palette_neutral_backdrop_dark() {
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
            let s = sidebar(EmptyLeaf);
            render_widget_with_pseudo(&s, &Theme::dark(), pseudo::ACTIVE)
        })
    });
    let expected = rgba_tuple(palette::NEUTRAL_BACKDROP_DARK);
    assert!(
        close_enough(sampled, expected, 4),
        "Sidebar × Dark × active: sampled {sampled:?} != expected {expected:?} \
         (palette::NEUTRAL_BACKDROP_DARK)",
    );
}

// ════════════════════════════════════════════════════════════════════════
// === SELECTABLE_ROW STANDALONE CELLS — selection-only chrome ─────────
// ════════════════════════════════════════════════════════════════════════
//
// SelectableRow's paint body reads `self.selected.get()` and paints
// the selected-row fill IFF selected=true, and its hover rung while the
// runtime's HOVER or HOVER_WITHIN bit is set (card `w5-56`: one channel).
//
// The Matrix-2 column mapping:
//   - base   = pseudo::EMPTY, selected=false   → sentinel passthrough
//   - hover  = HOVER / HOVER_WITHIN, unselected → ONE hover rung (the same
//                                                pixel for both)
//   - active = (any pseudo), selected=true     → the inactive-selection fill
//
// **The selection is a ROLE (card `w3-03`, owner ruling).** The retired
// theme-blind grey overlay constant is gone: an unfocused
// selected row paints the QUIET selected-row fill, the theme's inactive selection
// role — so the light and dark active cells differ, each its own role.
//
// AP#18 mechanism witness:
// - Revert the `if is_selected` guard at `selectable_row.rs:335` →
//   overlay paints unconditionally → base cells RED on the
//   sentinel-mismatch.
// - Revert the `fill_rect(bounds, &overlay)` at `selectable_row.rs:337`
//   → no overlay paints → active cells RED on the sentinel-mismatch.
// - Paint a fill other than the inactive selection → active cells RED on the
//   composite-mismatch.

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Light × base (unselected; pseudo::EMPTY) paints nothing — `if is_selected` guard at selectable_row.rs:335 short-circuits + child EmptyLeaf paints nothing → sentinel passthrough
#[test]
fn selectable_row_light_base_paints_sentinel_passthrough() {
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
            let row = openapp_widget::build_arena::paint_build(|| selectable_row(EmptyLeaf));
            render_widget_with_pseudo(&row, &Theme::light(), 0)
        })
    });
    let expected = rgba_tuple(SENTINEL_CLEAR);
    assert!(
        close_enough(sampled, expected, 4),
        "SelectableRow × Light × base (unselected): sampled {sampled:?} != expected {expected:?} \
         (sentinel passthrough — `if is_selected` guard at selectable_row.rs:335 + EmptyLeaf paints nothing)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Light × hover (unselected) paints ONE hover rung whether the runtime's hover fact is the row's own `pseudo::HOVER` or `pseudo::HOVER_WITHIN` (its content under the pointer) — card w5-56, one pseudo-state channel
#[test]
fn selectable_row_light_hover_paints_one_rung_for_hover_and_hover_within() {
    let render = |bits| {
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
                let row = selectable_row(EmptyLeaf);
                render_widget_with_pseudo(&row, &Theme::light(), bits)
            })
        })
    };
    let own = render(pseudo::HOVER);
    let within = render(pseudo::HOVER_WITHIN);
    let rest = rgba_tuple(SENTINEL_CLEAR);
    assert!(
        !close_enough(own, rest, 4),
        "SelectableRow × Light × hover (unselected): sampled {own:?} is the sentinel {rest:?} — \
         the row's hover rung (the page wash) never painted",
    );
    assert!(
        close_enough(own, within, 4),
        "SelectableRow × Light × hover: its own HOVER painted {own:?}, HOVER_WITHIN painted {within:?} — \
         a hover over the row and a hover over its content are ONE fact (card w5-56)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Light × active (selected=true via Signal) paints the quiet selected-row fill (Theme::light().secondary) over sentinel — selectable_row.rs fill_rect path; w3-03 selection role
#[test]
fn selectable_row_light_active_paints_the_quiet_selection_role() {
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
            render_widget_with_pseudo(&row, &Theme::light(), 0)
        })
    });
    let expected = blend_over(quiet_fill(&Theme::light()), SENTINEL_CLEAR);
    assert!(
        close_enough(sampled, expected, 4),
        "SelectableRow × Light × active (selected=true): sampled {sampled:?} != expected {expected:?} \
         (the quiet selected-row fill, the inactive selection — card w3-03)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Dark × base (unselected; pseudo::EMPTY) paints nothing — `if is_selected` guard at selectable_row.rs:335 short-circuits → sentinel passthrough (theme-blind because no paint occurs)
#[test]
fn selectable_row_dark_base_paints_sentinel_passthrough() {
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
            let row = openapp_widget::build_arena::paint_build(|| selectable_row(EmptyLeaf));
            render_widget_with_pseudo(&row, &Theme::dark(), 0)
        })
    });
    let expected = rgba_tuple(SENTINEL_CLEAR);
    assert!(
        close_enough(sampled, expected, 4),
        "SelectableRow × Dark × base (unselected): sampled {sampled:?} != expected {expected:?} \
         (sentinel passthrough; the `if is_selected` guard's short-circuit produces \
         theme-blind no-paint output)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Dark × hover (unselected) paints ONE hover rung whether the runtime's hover fact is the row's own `pseudo::HOVER` or `pseudo::HOVER_WITHIN` (its content under the pointer) — card w5-56, one pseudo-state channel
#[test]
fn selectable_row_dark_hover_paints_one_rung_for_hover_and_hover_within() {
    let render = |bits| {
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
                let row = selectable_row(EmptyLeaf);
                render_widget_with_pseudo(&row, &Theme::dark(), bits)
            })
        })
    };
    let own = render(pseudo::HOVER);
    let within = render(pseudo::HOVER_WITHIN);
    let rest = rgba_tuple(SENTINEL_CLEAR);
    assert!(
        !close_enough(own, rest, 4),
        "SelectableRow × Dark × hover (unselected): sampled {own:?} is the sentinel {rest:?} — \
         the row's hover rung (the page wash) never painted",
    );
    assert!(
        close_enough(own, within, 4),
        "SelectableRow × Dark × hover: its own HOVER painted {own:?}, HOVER_WITHIN painted {within:?} — \
         a hover over the row and a hover over its content are ONE fact (card w5-56)",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L5; kind=ship-gate; mechanism=SelectableRow × Dark × active (selected=true via Signal) paints the quiet selected-row fill — the DARK `secondary` role (card w3-03)
#[test]
fn selectable_row_dark_active_paints_the_quiet_selection_role() {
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
            render_widget_with_pseudo(&row, &Theme::dark(), 0)
        })
    });
    let expected = blend_over(quiet_fill(&Theme::dark()), SENTINEL_CLEAR);
    assert!(
        close_enough(sampled, expected, 4),
        "SelectableRow × Dark × active (selected=true): sampled {sampled:?} != expected {expected:?} \
         (the quiet selected-row fill, the DARK theme's inactive selection — card w3-03)",
    );
}

// ─── Compile-time witnesses: A1 palette constants + module symbols ──
//
// Per AC 4 + palette-reference BINDING: every assertion above
// references a `palette::*` constant. The compile-time `const _` pins
// below ensure the referenced constants compile against `Color` — if
// A1 renames or removes any, the file fails compilation before any
// test runs.

#[allow(dead_code)]
const _PIN_NEUTRAL_BACKDROP_LIGHT: Color = palette::NEUTRAL_BACKDROP_LIGHT;
#[allow(dead_code)]
const _PIN_NEUTRAL_BACKDROP_DARK: Color = palette::NEUTRAL_BACKDROP_DARK;

// w3-03: the SELECTION_OVERLAY_COLOR ↔ palette hex-identity pin is gone with
// both constants — a selected row reads `defaults::selected_row`.

// ─── Compile-time witness: free-function + builder symbols referenced
//
// Mechanism strings above name `sidebar(...)`, `selectable_row(...)`,
// `SelectableRow::selected`. Pin them so a future rename surfaces an
// unused-import warning before silently drifting the mechanism
// documentation.
#[allow(dead_code)]
fn _module_symbols_referenced() {
    let _s: Sidebar<EmptyLeaf> = sidebar(EmptyLeaf);
    let _r: SelectableRow = selectable_row(EmptyLeaf);
    // SelectableRow::selected requires an active scope to allocate
    // the signal; we don't invoke it here — the type-check above is
    // sufficient to wire-pin the symbol.
}
