//! **Phase 6.7 find-bar gap FB6 — themed find-bar backdrop is OPAQUE
//! (coverage-shaped GREEN seam, NOT an intentional RED).**
//!
//! # Why this is a GREEN seam, not a RED witness
//!
//! The FB6 mandate (a normal-looking find bar) is delivered as the
//! *visual half* of the Stage-1 arena conversion + Stage-2 `TextField`
//! embed — focus-ring, search-field box, opaque themed backdrop,
//! anchor/button-set, labels. Most of that is a behavioral RED (no
//! focus-ring stroke today; no inset field rect today). This one
//! sub-invariant — **the themed backdrop is opaque** — is *already
//! true by construction* on `main`: `FindBarBody::paint`
//! (`find_bar.rs:969`) reads `solid_or_fallback(&ctx.app_theme().surface,
//! FALLBACK_BACKDROP_COLOR)`, and under a real themed cascade
//! (`ComputedStyle::from_theme`) `ctx.app_theme().surface` is
//! `Paint::Solid(theme.surface)` = `NEUTRAL_SURFACE_WHITE` (light,
//! `#FFFFFF`) or `NEUTRAL_SURFACE_DARK` (dark, `#2C2C2E`) — **both
//! alpha 255**. The non-opaque `FALLBACK_BACKDROP_COLOR` (`#FFFFFFEE`,
//! alpha 238) only fires under the `.no_theme()` / `ThemeIntent::Disabled`
//! opt-out world and is the intentional Disabled-intent legibility floor
//! (`find_bar.rs:715`), explicitly OUT of this seam's scope.
//!
//! So a clean behavioral RED here is infeasible (the production themed
//! path is opaque-by-construction). Per the WORKFLOW_PLANNING_GUIDE
//! coverage allowance, this ships a **mutation-resistant GREEN seam**
//! that PINS the production-themed-path-is-opaque invariant so the
//! Stage-1/Stage-2 arena rewrite cannot silently wire the alpha-238
//! fallback into the themed path. `is_red=false`.
//!
//! # Mechanism (band-aid-immune observable)
//!
//! Drive the REAL production paint body: build a `FindBar` via the
//! public `find_bar()` builder, construct a `PaintCtx` rooted at
//! `ComputedStyle::from_theme(&Theme::light())` / `&Theme::dark())`
//! (the exact root the runtime's per-window cascade installs), and
//! paint it through `<FindBar as FindBarOverlay>::paint` into a
//! `MockPainter`.
//!
//! **phase7.2-glass update**: under a THEMED cascade (`surface_is_themed`,
//! find_bar.rs:2108-2126) the backdrop is no longer a `FillRrect` — it is a
//! first-class `glass_rrect` op recorded by `MockPainter` as
//! `PaintCall::Material { rect, radius, params }` (mock.rs:326-335). The op
//! carries the material's TRANSLUCENT tint (`GlassParams::bar_tinted(surface)` =
//! the theme surface RGB at `BAR.tint`'s ~8% alpha, `find_bar.rs`/`glass.rs`),
//! because the mock records the op VERBATIM and never rasterizes. In the live
//! headless SkiaPainter this glass op DEGRADES to an opaque frost cover =
//! `params.tint().with_alpha(0xFF)` = the theme surface color at full alpha. So
//! the observable this seam pins is: the backdrop is the GlassRrect op, and its
//! degraded opaque frost (`params.tint().with_alpha(0xFF)`) is a FULLY OPAQUE
//! (alpha 255) `theme.surface` color, NOT the `0xFFFFFFEE` `.no_theme()`
//! fallback. (The FIRST recorded `FillRrect` is now the INSET search-field box,
//! not the backdrop — reading it would be a category error.)
//!
//! # Mutation that flips this RED (the guard's teeth)
//!
//! In `find_bar.rs` (the FB6 Stage-1 arena-mounted `FindBarBody`),
//! wire the alpha-238 fallback into the THEMED path, e.g. by making the
//! themed `glass_rrect` tint derive from `FALLBACK_BACKDROP_COLOR` instead of
//! the cascaded `ctx.app_theme().surface` (so `params.tint().with_alpha(0xFF)` no longer
//! equals the opaque `theme.surface`), or by dropping the `surface_is_themed`
//! branch so the themed path paints the alpha-238 fallback. The recorded
//! GlassRrect tint's opaque frost then equals `0xFFFFFFFF`-fallback-RGB (or the
//! op degrades to the alpha-238 fallback) under BOTH cascades → the assertions
//! below fire RED. Restore the `ctx.app_theme().surface`-derived glass tint → GREEN.
//! (The sibling pixel probe
//! `seam_p4_2_0c_findbar_paint_body_samples_dark_theme.rs` catches the
//! same revert at the framebuffer; THIS seam catches it at the op-stream
//! and additionally pins the OPACITY invariant the pixel probe's
//! over-the-dark-clear composite cannot isolate.)
//!
//! # AP#18 revert-replay
//!
//! Revert the themed-path `ctx.app_theme().surface` read to the alpha-238
//! literal as above → RED (both cascades). Restore → GREEN. The
//! invariant is now pinned: the themed find-bar backdrop is opaque.
//!
//! # Registry
//!
//! DO-NOT-delete / DO-NOT-`#[ignore]`. This is a permanent coverage
//! guard, not a transient RED. Registry pointer:
//! `docs/build/phase6.7-findbar/INDEX.md` (gap FB6).

#![forbid(unsafe_code)]

#[path = "../style_support/findbar_fixture.rs"]
mod findbar_fixture;
use findbar_fixture::FindBarFixture;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_style::{palette, Theme};
use openapp_widgets::find_bar;

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
// openapp-widgets paint tests touch the main-thread-pinned signal runtime
// (FindBar holds `Signal<String>` query state); serialize every body onto
// one persistent worker thread so they all observe the same main thread.

use openapp_widgets_testkit::on_main;

/// The intentional `.no_theme()` Disabled-intent legibility-floor
/// fallback. Out of this seam's scope — the themed path must NEVER paint
/// this (alpha 238). Mirrors `find_bar.rs::FALLBACK_BACKDROP_COLOR`.
const FALLBACK_BACKDROP_COLOR: Color = Color::from_rgba_u32(0xFFFF_FFEE);

/// A viewport wide+tall enough that `compute_bar_rect` anchors the
/// 400×36 bar fully on-canvas (top-right, 12px margin).
const VIEWPORT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 600.0,
        height: 400.0,
    },
};

/// Paint `bar` under `theme`'s cascade root — the exact `ComputedStyle`
/// shape the runtime's per-window cascade installs
/// (`ComputedStyle::from_theme`) — and return the recorded backdrop
/// `GlassParams`. Under a themed cascade the backdrop is the FIRST (and only)
/// `glass_rrect` op (`surface_is_themed`, find_bar.rs:2108-2126) recorded as
/// `PaintCall::Material { params, .. }` (mock.rs:326-335). We also assert the
/// glass rect is the full bar pill so we know we grabbed the BACKDROP op, not
/// some other glass op.
fn paint_backdrop_glass(bar: &FindBarFixture, theme: &Theme) -> openapp_paint::BackdropMaterial {
    let mut painter = MockPainter::new();
    bar.paint(&mut painter, theme);
    // The bar pill anchors top-right at x = 600 - 400 - 12 = 188, y = 12,
    // size 400 × 36 (find_bar.rs:834/839/1019). The backdrop glass op covers
    // exactly this rect.
    let expected_bar: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(188.0, 12.0),
            size: Size {
                width: 400.0,
                height: 36.0,
            },
        };
    for call in &painter.calls {
        if let PaintCall::Material { params, rect, .. } = call {
            assert!(
                (rect.origin.x - expected_bar.origin.x).abs() < 0.5
                    && (rect.origin.y - expected_bar.origin.y).abs() < 0.5
                    && (rect.size.width - expected_bar.size.width).abs() < 0.5
                    && (rect.size.height - expected_bar.size.height).abs() < 0.5,
                "FB6: the backdrop GlassRrect must cover the full bar pill \
                 {expected_bar:?}; got {rect:?}."
            );
            return *params;
        }
    }
    panic!(
        "FB6: expected a GlassRrect (the themed glass backdrop pill) from \
         FindBar::paint under a themed cascade; got {:?}",
        painter.calls
    );
}

/// Assert the themed glass backdrop's DEGRADED opaque frost is a fully-opaque
/// `theme.surface` color that is NOT the alpha-238 `.no_theme()` fallback.
///
/// The `MockPainter` records the glass op verbatim, so `params.tint()` carries the
/// material's TRANSLUCENT alpha (~8%). In the live headless SkiaPainter the
/// glass op degrades to an opaque frost cover = `params.tint().with_alpha(0xFF)`
/// (glass.rs rustdoc: the not-engaged branch forces the tint opaque). That
/// degraded frost is the pixel the user sees, and IT must be the opaque
/// `theme.surface`.
fn assert_opaque_themed_backdrop(
    params: &openapp_paint::BackdropMaterial,
    theme_name: &str,
    expected: Color,
) {
    let tint = params.tint();
    // The recorded tint is the theme surface RGB at the material's translucent
    // alpha — sub-0xFF by construction (the never-engaged branch's opacity
    // forcing is load-bearing, glass.rs). Pin that it is genuinely translucent
    // so a mutation that pre-opaques the preset (defeating the frost-forcing
    // observable) is caught.
    assert!(
        tint.a() < 0xFF,
        "FB6 [{theme_name}]: the recorded glass tint must be TRANSLUCENT \
         (sub-0xFF alpha, the material's wash); got alpha {}. An opaque preset \
         would let the never-engaged frost-forcing witness false-green.",
        tint.a()
    );

    // The DEGRADED opaque frost the SkiaPainter paints on the never-engaged
    // (live find bar) path.
    let frost = tint.with_alpha(0xFF);

    // (1) OPAQUE — the degraded frost has alpha 255 by construction, and it is
    // the theme.surface RGB. The alpha-238 fallback only fires under
    // `.no_theme()`.
    assert_eq!(
        frost.a(),
        255,
        "FB6 [{theme_name}]: the themed glass backdrop's opaque-frost degrade \
         must be FULLY OPAQUE (alpha 255). Got alpha {} ({frost:?}).",
        frost.a(),
    );

    // (2) NOT the alpha-238 fallback color. The `.no_theme()` Disabled floor is
    // #FFFFFFEE (alpha 238); the themed frost is opaque theme.surface. Compare
    // the recorded translucent tint against the fallback too (a mutation wiring
    // the fallback into the themed glass tint would surface here).
    assert_ne!(
        tint, FALLBACK_BACKDROP_COLOR,
        "FB6 [{theme_name}]: the themed glass tint must NOT be the #FFFFFFEE \
         FALLBACK_BACKDROP_COLOR (the `.no_theme()` Disabled legibility floor). \
         It reached the themed glass op — the paint body did NOT derive the \
         tint from ctx.app_theme().surface."
    );
    assert_ne!(
        frost, FALLBACK_BACKDROP_COLOR,
        "FB6 [{theme_name}]: the themed glass backdrop's opaque frost must NOT \
         be the #FFFFFFEE fallback."
    );

    // (3) Pin the exact opaque theme-surface identity per theme so a future
    // drift away from theme.surface is caught even if it stays
    // opaque-and-not-the-fallback. `expected` (NEUTRAL_SURFACE_WHITE/DARK) is
    // already opaque, so the frost must equal it exactly.
    assert_eq!(
        frost, expected,
        "FB6 [{theme_name}]: the themed glass backdrop's opaque frost must be \
         the cascaded ctx.app_theme().surface ({expected:?}). Got {frost:?} (glass \
         tint {tint:?})."
    );
}

// SEAM-TEST-TAXONOMY: cell=D2×L4; kind=mechanism-witness;
//   mechanism=FindBarBody themed backdrop GlassRrect tint derives from
//   ctx.app_theme().surface, degrading to an opaque frost (NOT the alpha-238
//   .no_theme() fallback) under a themed cascade.
/// **FB6 — the find-bar themed backdrop is opaque under BOTH the light
/// and dark cascade.** Mutation-resistant GREEN seam (see module
/// rustdoc); `is_red=false`.
#[test]
fn seam_p67_findbar_themed_backdrop_is_opaque() {
    on_main(|| {
        // Light cascade: ctx.app_theme().surface = NEUTRAL_SURFACE_WHITE (#FFFFFF,
        // opaque) → the glass tint's opaque frost is #FFFFFFFF.
        let bar_light: FindBarFixture = FindBarFixture::new(find_bar().query("").build(), VIEWPORT);
        let light_glass = paint_backdrop_glass(&bar_light, &Theme::light());
        assert_opaque_themed_backdrop(&light_glass, "light", palette::NEUTRAL_SURFACE_WHITE);

        // Dark cascade: ctx.app_theme().surface = NEUTRAL_SURFACE_DARK (#2C2C2E,
        // opaque) → the glass tint's opaque frost is #2C2C2EFF.
        let bar_dark: FindBarFixture = FindBarFixture::new(find_bar().query("").build(), VIEWPORT);
        let dark_glass = paint_backdrop_glass(&bar_dark, &Theme::dark());
        assert_opaque_themed_backdrop(&dark_glass, "dark", palette::NEUTRAL_SURFACE_DARK);
    });
}
