//! **Phase 7.2 (Liquid-Glass) — gap G6 RED witness: the FindBar backdrop
//! must be a real backdrop-SAMPLING glass op at the bar geometry, NOT the
//! round-7 opaque `vertical_glass` slab.**
//!
//! INTENTIONAL RED — EXPECTED TO FAIL until phase7.2-glass G6.
//!
//! # The defect this witness pins
//!
//! Under the real Cmd+F surfacing path + `Runtime::paint` overlay pass, the
//! find bar paints its backdrop pill at `find_bar.rs:2006-2015`:
//!
//! ```text
//! let bar_paint = if fg.a() > 0 {
//!     vertical_glass(bar_rect, backdrop_color, mix_color(backdrop_color, fg, 0.05))
//! } else {
//!     Paint::Solid(backdrop_color)
//! };
//! ctx.painter.fill_rrect(bar_rect, radius.xl, &bar_paint);
//! ```
//!
//! `vertical_glass` (`find_bar.rs:1469`) is an OPAQUE `Paint::LinearGradient`
//! (two all-opaque stops, surface → +5% fg) — the round-7 "glass" FAKE. It
//! covers the ENTIRE `bar_rect` band and samples NOTHING beneath it. Apple's
//! liquid-glass material is `blur(content beneath) × tint + specular rim`;
//! that requires a backdrop-sampling op (`Painter::glass_rrect`, gap G4), not
//! an opaque gradient. G6 replaces the slab fill with
//! `ctx.painter.glass_rrect(bar_rect, radius.xl, &GlassParams::BAR)` on
//! the overlay-phase (split-target) branch, keeping the hairline stroke +
//! inset field/button/chevron chrome on top and the opaque frost `Solid`
//! ONLY on the non-overlay-phase (`.no_theme()` / non-split-target) branch.
//!
//! (The fixture mounts a REAL themed cascade root — an OPAQUE `theme.surface`
//! via the production `Runtime::set_theme(ComputedStyle::from_theme(&Theme::
//! light()))`, the same cascade root the p4-theme-fix3 default-theme
//! subscription produces at `window_created`. That is the THEMED / glass world
//! — distinct from the TRANSPARENT-surface `.no_theme()` frost floor the sibling
//! `behav_p7_2_glass_findbar_frost_fallback_no_theme` seam exercises. Both worlds
//! have opaque `color` (`fg.a() > 0`); the surface alpha is what discriminates
//! them. Today, on the themed world, the exercised backdrop is the opaque
//! `vertical_glass` gradient slab — exactly the FAKE this card retires.)
//!
//! # Band-aid-immune observable (AP#15)
//!
//! This drives the PRODUCTION path — the REAL Cmd+F dispatcher then the REAL
//! `Runtime::paint` overlay pass into a `MockPainter` — and asserts on the
//! recorded op stream, never a return value or a flag:
//!
//!   ARM A (load-bearing, structured — the slab is GONE): there is NO opaque
//!   `fill_rrect` (`Paint::Solid` OR an all-opaque-stops `Paint::LinearGradient`)
//!   whose rect == the anchored `bar_rect`. RED today (the `vertical_glass`
//!   gradient slab IS recorded as exactly such a `FillRrect` at `bar_rect`).
//!   This arm is band-aid-immune by construction: re-adding `vertical_glass`
//!   ALONGSIDE the new op re-REDs it — the opaque full-band cover cannot
//!   coexist with the glass adoption.
//!
//!   ARM B (positive presence — the backdrop-sampling op EXISTS at the bar
//!   geometry + radius): the op stream contains a glass backdrop-sampling op
//!   (`PaintCall::Material`, gap G4) whose rect == `bar_rect` and whose
//!   radius == `theme.radius.xl`. Asserted via a STRUCTURED
//!   `matches!(call, PaintCall::Material { rect, radius, .. } if *rect ==
//!   bar_rect && *radius == theme.radius.xl)` match on the recorded op stream
//!   (the EXECUTION-TIME HARDENING hinge executed by the G6 greening commit —
//!   see below). Greens exactly when G4's op + G6's adoption both land. A
//!   return-value / flag cannot satisfy either arm — both read the actual ops
//!   handed to the painter on the live overlay pass.
//!
//! EXECUTION-TIME HARDENING NOTE (EXECUTED — G6 greening commit): ARM B was
//! upgraded from the planning-phase `Debug`-string scan (the bridge that kept
//! this witness COMPILING + RED-for-the-right-reason before G4's
//! `PaintCall::Material { rect, radius, params }` variant existed) to the
//! structured `matches!` match above, now that G4 has landed the variant. This
//! is a SANCTIONED same-commit witness-edit hinge (D2/D5, this card's banner):
//! it asserts the SAME observable, is NOT an assertion weakening, and AP#18
//! still holds against the structured form.
//!
//! # Production mechanism it greens on
//!
//! G6 replaces `find_bar.rs:2006-2015` `vertical_glass`/`fill_rrect` on the
//! overlay-phase branch with `ctx.painter.glass_rrect(bar_rect, radius.xl,
//! &GlassParams::BAR)` (gap G4's op). Depends on G4 (the op + Mock variant),
//! G1/G2 (the overlay-phase split target on which glass is non-degrading), and
//! G5 (the FB3 re-anchor to store purity). On the non-split / `.no_theme()`
//! branch the opaque frost `Solid` fallback stays — that branch is NOT
//! exercised here (bare `Runtime::new` resolves a theme).
//!
//! # AP#18 revert-replay
//!
//! Once green, reverting G6 (restoring the `vertical_glass`/`fill_rrect` slab
//! at `bar_rect`) re-REDs BOTH arms: ARM A because the opaque LinearGradient
//! full-band cover returns; ARM B because the `GlassRrect` op is no longer
//! emitted. Re-adding `vertical_glass` ALONGSIDE a `glass_rrect` (a band-aid
//! that "supplements" rather than replaces) re-REDs ARM A alone.
//!
//! # DO NOT delete / DO NOT `#[ignore]`
//!
//! This witness lands un-`#[ignore]`'d and STAYS RED until the G6 card greens
//! it. Deleting or ignoring it removes the only band-aid-immune proof that the
//! find-bar backdrop is a real backdrop-sampling glass op (not the opaque
//! round-7 slab) emitted at the bar geometry on the live overlay paint pass.
//!
//! Registry: see `docs/build/phase7.2-glass/INDEX.md` (gap G6).

#![forbid(unsafe_code)]

use std::sync::Once;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Paint, Painter};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_style::{ComputedStyle, Theme};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The find-bar backdrop corner radius (`find_bar.rs:1403`
/// **w3-02** — the bar's backdrop radius is `theme.radius.xl`, read here off
/// the baseline ramp rather than copied as a literal, so a ramp move re-points
/// this selector instead of silently failing to find the op.
/// . The glass op must be emitted at this
/// radius. Mirrored here (not imported — `find_bar.rs` const is private).
fn corner_radius() -> f32 {
    openapp_style::RadiusScale::baseline().xl
}

/// Install both registry factories once per test binary (mirrors
/// `p67_fb3_no_theme_backdrop_is_opaque.rs` / `find_bar_live_target_search.rs`).
fn install_defaults() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

/// Construct a fresh per-window [`Runtime`] with one [`TextField`] root, mounted
/// under a REAL themed cascade root (an OPAQUE `theme.surface` — the production
/// default-theme world, `ComputedStyle::from_theme(&Theme::light())`).
///
/// This install is load-bearing for the G6 discriminator (D1 co-greenability).
/// The find-bar backdrop paints REAL glass only when a real themed surface
/// resolved (an opaque `ctx.app_theme().surface`) and keeps the opaque frost
/// `FillRrect` floor on the TRANSPARENT-surface world (`.no_theme()`, exercised
/// by the sibling `behav_p7_2_glass_findbar_frost_fallback_no_theme` seam). Bare
/// `Runtime::new` alone resolves `ComputedStyle::root_default()`, whose
/// `surface` is `Paint::Solid(alpha 0)` (TRANSPARENT) — byte-identical to the
/// `.no_theme()` opt-out world — so it would take the frost floor, not glass.
/// Installing the themed cascade root via the production `Runtime::set_theme`
/// (the exact `ComputedStyle` the p4-theme-fix3 default-theme subscription
/// produces at `window_created`) makes this the THEMED / glass world the
/// witness's own banner describes, cleanly distinct from the transparent-surface
/// frost floor. `fg.a() > 0` holds either way (opaque `color`); the surface
/// alpha is what discriminates the two worlds.
fn make_runtime(window_id: WindowId, content: &str) -> (Runtime, WidgetId, Size) {
    install_defaults();
    let model = EditHistory::new(openapp_text::GapBuffer::from(content.to_string()));
    let widget: TextField<EditHistory<openapp_text::GapBuffer>> = text_field(model).build();
    let mut runtime = Runtime::new(window_id);
    runtime.set_find_bar(openapp_widgets::find_bar_surface);
    // Install the production default-theme cascade root (opaque `surface`) — the
    // themed / glass world (see fn doc). Without this the surface is transparent
    // and the backdrop takes the frost floor, not glass.
    runtime.set_theme(ComputedStyle::from_theme(&Theme::light()));
    let (id, _handle) = runtime.insert_dyn_scoped(Box::new(widget));
    runtime.set_root(id);
    // Wide viewport so the 400px bar anchors well clear of the origin; its
    // rect is then unambiguous in the op stream.
    let viewport = Size {
        width: 800.0,
        height: 600.0,
    };
    runtime.layout(viewport);
    (runtime, id, viewport)
}

/// Drive a `Runtime::paint` call into a `MockPainter` and return the recorded
/// call sequence (the production overlay paint pass runs here).
fn paint_into_mock(runtime: &mut Runtime) -> Vec<PaintCall> {
    let mut painter = MockPainter::new();
    runtime.paint(&mut painter as &mut dyn Painter);
    painter.calls
}

/// Replicate `find_bar.rs::compute_bar_rect`: the bar anchors to the
/// viewport's top-right corner with a 12px margin; canonical BAR_WIDTH=400,
/// BAR_HEIGHT=36 (phase6.7 UI-polish rounds 4/6). Both the production rect and
/// this mirror come from the same float arithmetic, so an exact match is
/// correct.
fn compute_bar_rect(viewport: Size) -> Rect {
    const BAR_WIDTH: f32 = 400.0;
    const MARGIN: f32 = 12.0;
    const BAR_HEIGHT: f32 = 36.0;
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(viewport.width - BAR_WIDTH - MARGIN, MARGIN),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// `true` iff `paint` is an OPAQUE full-band cover — a `Paint::Solid` with
/// alpha 0xFF, or a `Paint::LinearGradient` whose EVERY stop is alpha 0xFF
/// (Skia interpolates alpha linearly, so all-opaque stops ⇒ opaque
/// everywhere). This is the shape of the round-7 `vertical_glass` slab.
fn is_opaque_cover(paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => c.a() == 0xFF,
        Paint::LinearGradient(g) => {
            !g.stops.is_empty() && g.stops.iter().all(|(_, c)| c.a() == 0xFF)
        }
        _ => false,
    }
}

/// **G6 RED witness.** The find-bar backdrop, painted on the real Cmd+F →
/// `Runtime::paint` overlay pass, must be a real backdrop-SAMPLING glass op at
/// `bar_rect` + `corner_radius()` (ARM B) — and the opaque `vertical_glass` slab
/// covering the full `bar_rect` band must be GONE (ARM A). RED today: the
/// backdrop is the opaque `vertical_glass` `LinearGradient` slab, and no glass
/// op is recorded.
#[test]
fn glass_findbar_backdrop_uses_glass_op_not_opaque_slab() {
    on_main(|| {
        let (mut runtime, _id, viewport) = make_runtime(
            WindowId::from_raw(std::num::NonZeroU64::new(750).unwrap()),
            "hello world",
        );

        // Surface the bar via the canonical Cmd+F production path.
        let _ = runtime.dispatch_event(&{
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".to_string()),
                modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                repeat: false,
            }
            .build()
        });
        assert!(
            runtime.find_bar_mut().is_some(),
            "PRE: Cmd+F must surface the find bar (production surfacing path; \
             independent of the G6 glass-adoption fix). A failure here is a \
             SETUP error, not the G6 assertion."
        );

        // Drive the production overlay paint pass into the spy painter.
        let calls = paint_into_mock(&mut runtime);
        let bar_rect = compute_bar_rect(viewport);

        // ── PRE: the overlay pass actually ran and painted at the bar rect.
        // (Some op — the slab today, a glass op after G6 — is recorded at
        // bar_rect. If NOTHING is at bar_rect the overlay pass didn't run /
        // the geometry mirror is stale: a SETUP failure, not the assertion.)
        let anything_at_bar = calls.iter().any(|c| {
            // Structured rect (fill/stroke ops) OR the Debug-string rect
            // (a future glass op, whose variant we can't name pre-G4).
            c.rect() == Some(bar_rect) || debug_mentions_rect(c, bar_rect)
        });
        if !anything_at_bar {
            for (i, c) in calls.iter().enumerate() {
                eprintln!("op#{i}: {c:?}");
            }
        }
        assert!(
            anything_at_bar,
            "PRE: the find-bar overlay paint pass must record SOME op at \
             compute_bar_rect(viewport) = {bar_rect:?} (the backdrop). Absent \
             ⇒ the overlay pass did not run or the geometry mirror is stale — \
             a SETUP failure, NOT the G6 assertion."
        );

        // ── ARM A (load-bearing, structured): the opaque `vertical_glass`
        // slab covering the FULL bar_rect band is GONE. RED today.
        let opaque_slab = calls.iter().find_map(|c| {
            let rect = c.rect()?;
            if rect != bar_rect {
                return None;
            }
            let paint = c.fill_paint()?;
            if is_opaque_cover(paint) {
                Some(paint.clone())
            } else {
                None
            }
        });
        assert!(
            opaque_slab.is_none(),
            "G6 ARM A: the find-bar backdrop must NOT be an OPAQUE full-band \
             cover at bar_rect ({bar_rect:?}) — the round-7 `vertical_glass` \
             slab (an all-opaque-stops LinearGradient, or a Solid) must be \
             REPLACED by the backdrop-sampling glass op, not merely \
             supplemented. Found an opaque cover fill: {opaque_slab:?}. AP#18: \
             re-adding `vertical_glass` (even alongside a glass op) re-REDs \
             this arm.",
        );

        // ── ARM B (positive presence): a backdrop-sampling glass op EXISTS
        // at bar_rect + corner_radius(). STRUCTURED form (the EXECUTION-TIME
        // HARDENING NOTE hinge): now that G4 has landed
        // `PaintCall::Material { rect, radius, params }`, this reads the
        // recorded variant DIRECTLY via a `matches!` on the op stream —
        // asserting the SAME observable the pre-G4 `Debug`-string bridge did,
        // not a weakening (a return value / flag still cannot satisfy it; it
        // reads the actual ops handed to the painter). Radius match is exact:
        // production and this mirror both resolve `theme.radius.xl` (w3-02).
        let radius_xl = corner_radius();
        let has_glass_op = calls.iter().any(|c| {
            matches!(
                c,
                PaintCall::Material { rect, radius, .. }
                    if *rect == bar_rect && *radius == radius_xl
            )
        });
        if !has_glass_op {
            for (i, c) in calls.iter().enumerate() {
                eprintln!("op#{i}: {c:?}");
            }
        }
        assert!(
            has_glass_op,
            "G6 ARM B: the find-bar overlay pass must emit a backdrop-SAMPLING \
             glass op (gap G4 `PaintCall::Material` from \
             `glass_rrect(bar_rect, corner_radius(), &GlassParams::BAR)`) at \
             rect == {bar_rect:?} and radius == {radius_xl}. None recorded \
             — the backdrop is still the opaque `vertical_glass` fake. AP#18: \
             reverting G6 (restoring the slab) drops this op ⇒ re-RED.",
        );
    });
}

/// `true` iff the DERIVED `Debug` string of `call` mentions this exact rect.
/// Used ONLY by the SETUP `anything_at_bar` guard so a future glass op (whose
/// variant we cannot name pre-G4) counts as "the overlay pass painted at the
/// bar rect".
fn debug_mentions_rect(call: &PaintCall, rect: Rect) -> bool {
    let s = format!("{call:?}");
    s.contains(&format!("{rect:?}"))
}
