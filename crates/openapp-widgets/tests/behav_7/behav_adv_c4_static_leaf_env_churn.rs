//! **Adversarial conformance — Card U (C4): static/leaf layout under env churn.**
//!
//! Condition class **C4** (environment change — scale / theme / RTL — applied to
//! a subtree of the leaf & layout widgets: Badge, Divider, Icon, LcdDisplay,
//! GroupBox, Form, Grid, Spacer, Stack, labeled, CustomPaint). The census marks
//! C4 pinned only in STEADY STATE; the P2 completeness gap this card closes is
//! whether these paint-only / layout leaves actually RE-RESOLVE their painted
//! output when the environment churns, or whether any of them cached a
//! build-time snapshot of the theme colour / device scale / direction.
//!
//! # Oracle (the documented contract these cells assert)
//!
//! `docs/ARCHITECTURE.md` §8.4.1 (the "canonical paint-body preamble") + the
//! per-widget rustdoc are unambiguous that a widget paint body reads the LIVE
//! `ctx.theme` / `ctx.scale_factor` / `ctx.app_theme()` EACH paint (the
//! reactive-by-design cascade — "`ctx.theme` is the single per-node style
//! carrier … all `ctx.theme` consumers automatically read the cascaded value";
//! `crates/openapp-widget/src/paint.rs`). So the documented post-condition is:
//! after an env swap + repaint, the leaf's op-stream carries the NEW theme
//! colour / NEW device-snapped geometry — never the stale one. WIDGETS.md §57
//! (LcdDisplay), §6/§8 (Divider), §38 (Badge) all defer their colours to the
//! cascade.
//!
//! There is NO documented promise that the STATIC LAYOUT widgets (GroupBox /
//! Form / labeled) MIRROR their own frame/title geometry under an RTL flip — so
//! the RTL cell is a NO_SPEC characterisation (mirrors the Card-N
//! SegmentedControl RTL witness: coherent-but-unmirrored, doctrine proposal),
//! not a failing pin. Likewise CustomPaint's `|painter, size|` body is documented
//! to receive the LOGICAL `Size` and paint in local logical coords (the runtime
//! applies device scale at the canvas) — so the closure is scale-BLIND by
//! design; the NO_SPEC cell pins that it re-invokes each paint (a scale-change
//! repaint re-runs it) while recording the scale-access observation for the doc.
//!
//! # Band-aid immunity
//!
//! The load-bearing observable is the EXACT `Paint` colour / snapped `Rect` the
//! widget hands the recording `MockPainter` (`FillRrect { paint }` /
//! `FillRect { rect }`) — never a getter, never source text, never no-crash. A
//! widget that ignored `ctx.theme` (cached the colour) emits the SAME colour at
//! both themes → the cell re-REDs; a Divider that ignored `ctx.scale_factor`
//! emits the SAME snapped rect at both scales → re-REDs. The live cell adds a
//! HeadlessHarness pixel + framedump pair as human-review evidence, never as the
//! sole oracle.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Styled;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Size, WidgetId};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{snap_fill_extent, Color, Paint, Painter};
use openapp_style::{palette, Theme};
use openapp_widget::{Renderable, WidgetArena};

/// Direct-drive a leaf `Renderable::paint` into a recording `MockPainter`,
/// with FULL control over the environment axes the card churns: the cascaded
/// `ComputedStyle` (theme), the device `scale_factor`, the resolved app `Theme`
/// (`ctx.app_theme()`), and the window `LayoutDirection`. Returns the recorded
/// op-stream.
///
/// This is the sanctioned MockPainter+PaintCtx::new idiom (mirrors
/// `common::paint_into_mock` / `behav_a11y_scale_textrun_sweep::paint_once`),
/// chosen over `HeadlessHarness::with_scale_factor` which is flaky under nextest
/// (MEMORY: use MockPainter + PaintCtx::new(scale) for scale assertions).
fn paint_env<W: Renderable + ?Sized>(
    w: &W,
    bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    scale: f32,
    app_theme: Theme,
    direction: LayoutDirection,
) -> Vec<PaintCall> {
    let arena = WidgetArena::new();
    let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut painter = MockPainter::new();
    {
        let mut ctx = openapp_widgets_testkit::PaintFixture::new(&app_theme)
            .clone()
            .scale_factor(scale)
            .context(&mut painter as &mut dyn Painter, id, &arena);
        ctx.direction = direction;
        w.paint(&mut ctx, bounds);
    }
    painter.calls
}

/// Extract the `Paint::Solid` colour from a `FillRrect` op, if that variant.
fn fill_rrect_color(call: &PaintCall) -> Option<Color> {
    match call {
        PaintCall::FillRrect {
            paint: Paint::Solid(c),
            ..
        } => Some(*c),
        _ => None,
    }
}

/// All `FillRrect` colours in the stream, in order.
fn fill_rrect_colors(calls: &[PaintCall]) -> Vec<Color> {
    calls.iter().filter_map(fill_rrect_color).collect()
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-1 — THEME swap re-resolves a leaf's lit colour (LcdDisplay).
//   Verdict: GREEN (documented cascade contract holds).
// ─────────────────────────────────────────────────────────────────────

/// LcdDisplay lit segments paint `ctx.theme.color` (WIDGETS.md §57 — "Colors
/// read the cascaded theme unless `.color()` overrides"). Under `Theme::light()`
/// the cascade root colour is `NEUTRAL_TEXT_BLACK` (#000000); under
/// `Theme::dark()` it is `NEUTRAL_SURFACE_WHITE` (#FFFFFF). So a theme swap must
/// flip the lit-segment `FillRrect` colour black→white. A cached-at-build colour
/// would emit black at BOTH → RED.
#[test]
fn u1_lcd_theme_swap_reresolves_lit_segment_color() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 120.0,
                height: 48.0,
            },
        };
        // "8" lights all seven segments → the lit colour is unambiguously present.
        let lcd = openapp_widgets::lcd_display("8");

        let light = paint_env(&lcd, bounds, 1.0, Theme::light(), LayoutDirection::Ltr);
        let dark = paint_env(&lcd, bounds, 1.0, Theme::dark(), LayoutDirection::Ltr);

        let light_colors = fill_rrect_colors(&light);
        let dark_colors = fill_rrect_colors(&dark);
        assert!(
            !light_colors.is_empty() && !dark_colors.is_empty(),
            "non-vacuity: LcdDisplay must emit fill_rrect segment bars \
             (light={}, dark={})",
            light_colors.len(),
            dark_colors.len()
        );

        // The LIT colour is the max-alpha fill (the dim/ghost segments are a
        // DIM_ALPHA derivation). Under light the lit colour is opaque black;
        // under dark it is opaque white.
        let lit_light = light_colors
            .iter()
            .copied()
            .find(|c| c.a() == 0xFF)
            .expect("a lit (opaque) segment under light theme");
        let lit_dark = dark_colors
            .iter()
            .copied()
            .find(|c| c.a() == 0xFF)
            .expect("a lit (opaque) segment under dark theme");

        assert_eq!(
            (lit_light.r(), lit_light.g(), lit_light.b()),
            (
                palette::NEUTRAL_TEXT_BLACK.r(),
                palette::NEUTRAL_TEXT_BLACK.g(),
                palette::NEUTRAL_TEXT_BLACK.b()
            ),
            "under Theme::light() the LcdDisplay lit segment must paint the \
             cascade-root foreground BLACK (#000000); got {lit_light:?}"
        );
        assert_eq!(
            (lit_dark.r(), lit_dark.g(), lit_dark.b()),
            (
                palette::NEUTRAL_SURFACE_WHITE.r(),
                palette::NEUTRAL_SURFACE_WHITE.g(),
                palette::NEUTRAL_SURFACE_WHITE.b()
            ),
            "after the light→dark theme swap the lit segment must RE-RESOLVE to \
             the dark cascade-root foreground WHITE (#FFFFFF); got {lit_dark:?}. \
             An unchanged black ⇒ the theme swap never reached the paint body \
             (cached colour) — C4 re-resolve BROKEN."
        );
        assert_ne!(
            (lit_light.r(), lit_light.g(), lit_light.b()),
            (lit_dark.r(), lit_dark.g(), lit_dark.b()),
            "the lit colour MUST differ across the theme swap"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-2 — THEME swap re-resolves a leaf's fill (Badge).
//   Verdict: GREEN.
// ─────────────────────────────────────────────────────────────────────

/// A default `Badge::label` (no `.color`, no `.severity`) paints its pill with
/// the painting theme's `error` role (`ctx.app_theme()`,
/// `badge.rs::resolved_fill_and_ink`). The stock light and dark `error` are the
/// same red (theme-roles), so the swap goes light → a BRANDED theme whose
/// `error` differs. The pill is a `FillRrect`, so MockPainter captures the
/// exact colour. A badge that read the theme only at build → same fill both
/// ways → RED.
#[test]
fn u2_badge_theme_swap_reresolves_destructive_fill() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 40.0,
                height: 16.0,
            },
        };
        let badge = openapp_widgets::Badge::label("NEW");
        let mut brand = Theme::light();
        brand.error = Color::rgb(0x12, 0x34, 0x56);

        let light = paint_env(&badge, bounds, 1.0, Theme::light(), LayoutDirection::Ltr);
        let branded = paint_env(&badge, bounds, 1.0, brand.clone(), LayoutDirection::Ltr);

        let pill_light = fill_rrect_colors(&light)
            .into_iter()
            .next()
            .expect("badge label pill emits a fill_rrect under light theme");
        let pill_branded = fill_rrect_colors(&branded)
            .into_iter()
            .next()
            .expect("badge label pill emits a fill_rrect under the branded theme");

        assert_eq!(
            pill_light,
            openapp_style::defaults::badge_fill(&Theme::light()),
            "light-theme badge pill must be the light `error` role's badge fill \
             (`defaults::badge_fill`); got {pill_light:?}"
        );
        assert_eq!(
            pill_branded, brand.error,
            "after the app-theme swap the badge pill must RE-RESOLVE to the \
             branded `error` role; got {pill_branded:?} — a stale stock red ⇒ \
             the theme swap never reached the paint body."
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-3 — SCALE swap re-resolves a leaf's device-snapped geometry (Divider).
//   Verdict: GREEN.
// ─────────────────────────────────────────────────────────────────────

/// The Divider is the canonical 1-logical-pixel filled line; its paint body
/// snaps the line's near edge to a whole DEVICE pixel via `ctx.snap_fill_rect`
/// reading the LIVE `ctx.scale_factor` (divider.rs, ARCH §7.2 step 4). Placed at
/// a FRACTIONAL logical y (`10.3`), the snapped `FillRect` origin.y differs by
/// scale: `round(10.3 × 1.0)/1.0 = 10.0` at sf=1, `round(10.3 × 2.0)/2.0 = 10.5`
/// at sf=2. A divider that hard-coded scale=1.0 would emit `10.0` at BOTH → RED.
#[test]
fn u3_divider_scale_swap_reresolves_snapped_line() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        // Fractional origin.y so the device-snap lands on DIFFERENT logical
        // values at sf=1 vs sf=2.
        let raw_y = 10.3_f32;
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, raw_y),
            size: Size {
                width: 200.0,
                height: 1.0,
            },
        };
        let divider = openapp_widgets::divider(); // default: horizontal, thickness 1.0, inset 0

        let extract_line_y = |calls: &[PaintCall]| -> f32 {
            calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::FillRect { rect, .. } => Some(rect.origin.y),
                    _ => None,
                })
                .expect("divider emits a fill_rect line")
        };

        let at1 = paint_env(&divider, bounds, 1.0, Theme::light(), LayoutDirection::Ltr);
        let at2 = paint_env(&divider, bounds, 2.0, Theme::light(), LayoutDirection::Ltr);

        let y1 = extract_line_y(&at1);
        let y2 = extract_line_y(&at2);

        // Oracle: the divider must apply the SAME device snap the paint body
        // documents, at the live scale.
        let (oracle_y1, _) = snap_fill_extent(raw_y, 1.0, 1.0);
        let (oracle_y2, _) = snap_fill_extent(raw_y, 1.0, 2.0);
        assert!(
            (y1 - oracle_y1).abs() < 1e-4,
            "sf=1.0 snapped line y must be {oracle_y1} (round(10.3×1)/1); got {y1}"
        );
        assert!(
            (y2 - oracle_y2).abs() < 1e-4,
            "sf=2.0 snapped line y must RE-RESOLVE to {oracle_y2} \
             (round(10.3×2)/2 = 10.5); got {y2}. If it equals {oracle_y1} the \
             divider ignored the new scale factor — C4 scale re-resolve BROKEN."
        );
        assert!(
            (y1 - y2).abs() > 0.4,
            "the snapped line position MUST differ across the scale swap \
             (sf=1→{y1}, sf=2→{y2})"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-4 — RTL flip on the STATIC LAYOUT widgets (GroupBox).
//   Verdict: NO_SPEC characterisation (direction-blind; doctrine proposal).
// ─────────────────────────────────────────────────────────────────────

/// GroupBox paints its OWN frame stroke + title paragraph directly from
/// `bounds`, reading NEITHER `ctx.direction` NOR any RTL mirroring (grep of
/// `group_box.rs` finds no `direction`/`is_rtl`). So flipping the window
/// `LayoutDirection` Ltr→Rtl leaves the GroupBox's own op-stream geometry
/// BYTE-IDENTICAL — the frame stroke rect and the title origin do not mirror.
///
/// VERDICT: NO_SPEC. WIDGETS.md never promises RTL mirroring for the static
/// layout containers (GroupBox / Form / labeled), so the DEFENSIBLE, coherent
/// behaviour is "direction-blind own-ink" (no crash, stable geometry). This cell
/// PINS that observed behaviour and records the DOCTRINE PROPOSAL: if RTL
/// mirroring is ever promised for these widgets, the title band + frame insets
/// must consult `ctx.direction.is_rtl()` — today they do not, exactly as the
/// Card-N SegmentedControl RTL cell characterises for its indicator.
///
/// The title band sits where the window starts, so under the flip the title
/// stands MIRRORED about the box (its glyphs do not mirror); the frame stroke
/// is symmetric about the box, so its geometry is unchanged.
#[test]
fn u4_rtl_flip_static_layout_widgets_are_direction_blind() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: 120.0,
            },
        };
        // A titled, bordered GroupBox so both a frame stroke AND a title
        // paragraph land in the op-stream.
        let gb = openapp_widgets::group_box("Settings");

        let ltr = paint_env(&gb, bounds, 1.0, Theme::light(), LayoutDirection::Ltr);
        let rtl = paint_env(&gb, bounds, 1.0, Theme::light(), LayoutDirection::Rtl);

        // Non-vacuity: the GroupBox emitted a frame stroke + a title paragraph.
        let stroke_ltr: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = ltr
            .iter()
            .filter_map(|c| match c {
                PaintCall::StrokeRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        let title_ltr: Vec<(
            openapp_geo::space::Point<openapp_geo::space::Committed>,
            Size,
        )> = ltr
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            })
            .collect();
        assert!(
            !stroke_ltr.is_empty(),
            "non-vacuity: GroupBox must emit a frame stroke_rrect"
        );
        assert!(
            !title_ltr.is_empty(),
            "non-vacuity: a titled GroupBox must draw its title paragraph"
        );

        let stroke_rtl: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = rtl
            .iter()
            .filter_map(|c| match c {
                PaintCall::StrokeRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();
        let title_rtl: Vec<(
            openapp_geo::space::Point<openapp_geo::space::Committed>,
            Size,
        )> = rtl
            .iter()
            .filter_map(|c| match c {
                PaintCall::DrawParagraph {
                    origin,
                    intrinsic_size,
                } => Some((*origin, *intrinsic_size)),
                _ => None,
            })
            .collect();

        // Characterisation pin: same op count + identical geometry under the
        // RTL flip. This is the coherent NO_SPEC behaviour (no crash, stable).
        assert_eq!(
            stroke_ltr.len(),
            stroke_rtl.len(),
            "GroupBox frame-stroke op COUNT must be direction-invariant"
        );
        assert_eq!(
            title_ltr.len(),
            title_rtl.len(),
            "GroupBox title-paragraph op COUNT must be direction-invariant"
        );
        for (a, b) in stroke_ltr.iter().zip(&stroke_rtl) {
            assert!(
                (a.origin.x - b.origin.x).abs() < 1e-4
                    && (a.size.width - b.size.width).abs() < 1e-4,
                "NO_SPEC characterisation: GroupBox does NOT mirror its frame \
                 under an RTL flip (Ltr rect {a:?} == Rtl rect {b:?}). DOCTRINE \
                 PROPOSAL: if RTL mirroring is promised for the static layout \
                 widgets, the frame/title must consult ctx.direction.is_rtl() — \
                 today they are direction-blind, which is coherent-but-unmirrored."
            );
        }
        for ((a, a_size), (b, _)) in title_ltr.iter().zip(&title_rtl) {
            let mirrored_x = bounds.size.width - (a.x + a_size.width);
            assert!(
                (b.x - mirrored_x).abs() < 0.5 && (a.y - b.y).abs() < 1e-4,
                "GroupBox title under the RTL flip must stand mirrored about the box \
                 (w5-105a): Ltr origin {a:?} (width {}), Rtl origin {b:?}, want x {mirrored_x}",
                a_size.width
            );
        }
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-5 — CustomPaint draw closure re-invokes each paint; scale-blind body.
//   Verdict: NO_SPEC (re-invoke holds; closure has no scale access — doc note).
// ─────────────────────────────────────────────────────────────────────

/// CustomPaint stores a `Box<dyn Fn(&mut dyn Painter, Size)>` PAINT BODY that
/// runs EVERY paint (custom_paint.rs — the closure is invoked inside
/// `Renderable::paint`, no memoisation). So a scale-change repaint re-invokes it.
/// The card names "assert the draw closure re-invokes at the new scale":
///
///  * RE-INVOKE (pinned GREEN within NO_SPEC): drive `paint` at sf=1.0 then
///    sf=2.0; the shared invocation counter increments each time and the emitted
///    fill op is present at BOTH scales → no stale cache short-circuits it.
///  * SCALE-BLIND (doc observation): the closure receives only the LOGICAL
///    `Size` (scale-independent). It is handed the SAME size at both scales and
///    has NO access to `ctx.scale_factor` — device resolution is applied at the
///    canvas by the runtime, so a closure that wants a device-crisp hairline
///    CANNOT read the scale. This is coherent (logical-coords contract) but the
///    doc/contract should state explicitly that CustomPaint's body is
///    scale-agnostic and the caller must express geometry in logical units.
#[test]
fn u5_custom_paint_closure_reinvokes_each_paint_and_is_scale_blind() {
    use std::cell::RefCell;

    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        let box_size = Size {
            width: 50.0,
            height: 30.0,
        };
        // Shared side-channel: record (invocation ordinal, the Size the closure
        // was handed) each paint.
        let log: Rc<RefCell<Vec<Size>>> = Rc::new(RefCell::new(Vec::new()));
        let log_c = Rc::clone(&log);

        let cp = openapp_widgets::custom_paint(box_size, move |painter, size| {
            log_c.borrow_mut().push(size);
            painter.fill_rect(
                openapp_geo::space::Rect::<openapp_geo::space::Local> {
                    origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(0.0, 0.0),
                    size,
                },
                &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(Color::rgba(
                    0x20, 0x80, 0xF0, 0xFF,
                )),
            );
        });

        let bounds = openapp_geo::space::Rect::<openapp_geo::space::Committed> {
            origin: openapp_geo::space::Point::new(8.0, 8.0),
            size: box_size,
        };

        let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
        let mut paint_custom_env =
            |widget: &openapp_widgets::CustomPaint,
             bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
             scale: f32,
             app_theme: Theme,
             direction: LayoutDirection| {
                geometry.publish_with_theme(
                    widget,
                    bounds,
                    openapp_style::ComputedStyle::from_theme(&app_theme),
                    Rc::new(app_theme.clone()),
                    direction,
                    0,
                );
                let arena = WidgetArena::new();
                let id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
                let mut painter = MockPainter::new();
                let fixture =
                    openapp_widgets_testkit::PaintFixture::new(&app_theme).scale_factor(scale);
                let mut ctx = fixture.context(&mut painter, id, &arena);
                ctx.direction = direction;
                geometry.paint(&mut ctx, widget);
                drop(ctx);
                painter.calls
            };

        let at1 = paint_custom_env(&cp, bounds, 1.0, Theme::light(), LayoutDirection::Ltr);
        let at2 = paint_custom_env(&cp, bounds, 2.0, Theme::light(), LayoutDirection::Ltr);

        // Re-invoke: the closure ran once per paint (no stale-cache skip), and
        // both paints emitted the fill op.
        let sizes = log.borrow().clone();
        assert_eq!(
            sizes.len(),
            2,
            "the CustomPaint draw closure must re-invoke on EACH paint (a \
             scale-change repaint re-runs it); ran {} time(s)",
            sizes.len()
        );
        let count_fills = |calls: &[PaintCall]| {
            calls
                .iter()
                .filter(|c| matches!(c, PaintCall::FillRect { .. }))
                .count()
        };
        assert_eq!(count_fills(&at1), 1, "closure's fill op present at sf=1.0");
        assert_eq!(
            count_fills(&at2),
            1,
            "closure's fill op present at sf=2.0 — the re-invoke emitted ink \
             again at the new scale"
        );

        // Scale-blind (doc observation): the closure was handed the SAME logical
        // size at both scales — it has no `ctx.scale_factor` channel. This is
        // the documented logical-coords contract, recorded here as a NO_SPEC
        // characterisation, not a failing pin.
        assert!(
            (sizes[0].width - sizes[1].width).abs() < 1e-4
                && (sizes[0].height - sizes[1].height).abs() < 1e-4,
            "NO_SPEC / doc observation: CustomPaint hands the closure the LOGICAL \
             size unchanged across scales ({:?} vs {:?}); the body is scale-blind \
             by design (device scale applied at the canvas). DOC PROPOSAL: state \
             explicitly that the draw body receives logical units and has no \
             scale-factor access.",
            sizes[0],
            sizes[1]
        );
        assert!(
            (sizes[0].width - box_size.width).abs() < 1e-4,
            "the closure size equals the resolved logical box size"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// Cell U-6 — LIVE theme swap re-resolves the painted frame (HeadlessHarness).
//   Verdict: GREEN (framedump + region-delta evidence).
// ─────────────────────────────────────────────────────────────────────

/// The "run live, not headless capture" cross-check for the theme axis: an
/// LcdDisplay rooted under a live `Signal<Theme>` (the same `.theme(sig)` churn
/// the Card-N SegmentedControl witness drives). Baseline paint under light, then
/// `theme_sig.set(Theme::dark())` + tick — the lit segments flip black→white, so
/// a probe region of REAL pixels changes materially between the two frames. A
/// theme swap that never repainted the leaf would leave the region byte-stable
/// → RED. Framedumps (before/after) are captured as human-review evidence.
#[test]
fn u6_live_theme_swap_reresolves_painted_leaf_subtree() {
    use openapp_paint::Paint as PPaint;

    use openapp_signals::{Signal, SignalRuntime};
    use openapp_style::Theme as STheme;
    use openapp_widget::WidgetApp;

    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };

        let window = Size {
            width: 200.0,
            height: 100.0,
        };
        let theme_sig: Signal<STheme> = Signal::new(STheme::light());

        // Wrap the LcdDisplay in a mid-gray Container so BOTH the light-theme
        // BLACK lit segments and the dark-theme WHITE lit segments contrast
        // against the backdrop (so the region delta is unambiguous regardless of
        // the window clear colour).
        let app = WidgetApp::new(move || {
            let lcd = openapp_widgets::lcd_display("8");
            let bg = openapp_widgets::container()
                .background(PPaint::Solid(Color::rgb(0x80, 0x80, 0x80)))
                .body(lcd);
            WidgetApp::root(bg)
        })
        .theme(theme_sig.clone());

        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = window;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/U/u6_00_light")
            .expect("scenario dump");

        // Sample a grid of interior probes and sum the RGB channels (macro so we
        // do not need a generic-over-app-type closure).
        macro_rules! region_luma {
            ($h:expr) => {{
                let mut sum = 0u64;
                let mut y = 10.0_f32;
                while y < 90.0 {
                    let mut x = 10.0_f32;
                    while x < 190.0 {
                        let p = $h.pixel_at_logical(x, y);
                        sum += p[0] as u64 + p[1] as u64 + p[2] as u64;
                        x += 4.0;
                    }
                    y += 4.0;
                }
                sum
            }};
        }
        let luma_light: u64 = region_luma!(harness);

        // ── C4 ADVERSITY: swap the live theme light→dark. ──
        theme_sig.set(STheme::dark());
        SignalRuntime::flush();
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut harness, "adversarial_framedumps/U/u6_01_dark")
            .expect("scenario dump");
        let luma_dark: u64 = region_luma!(harness);

        // The lit segments flip black→white: the region luminance must change
        // materially. (Even against a gray backdrop the flip moves many probe
        // pixels from < gray to > gray.)
        let delta = (luma_light as i64 - luma_dark as i64).unsigned_abs();
        assert!(
            delta > 500,
            "live theme swap must RE-RESOLVE the painted leaf subtree: the probe \
             region luminance must change materially (light={luma_light}, \
             dark={luma_dark}, |Δ|={delta}). A near-zero delta ⇒ the theme swap \
             did not repaint the LcdDisplay leaf — C4 live re-resolve BROKEN. \
             See framedumps u6_00_light.png / u6_01_dark.png."
        );
    });
}
