//! **Phase 5.8 CLEANUP (Fix A) — positive soundness witness for the
//! `p58-07` partial-repaint damage-clear color.**
//!
//! # What `p58-07` changed and why this proves it sound
//!
//! `p58-07` changed `Runtime::paint`'s partial-repaint damage-region clear
//! (`crates/openapp-widget/src/runtime.rs`, the
//! `partial_repaint_engaged && !idle_skip` arm) from re-deriving the clear
//! color inline as `ctx.theme.background` to sourcing it from
//! `self.clear_color()` — the SAME accessor `begin_frame_into` is fed via
//! `App::clear_color` for the whole-canvas clear on full frames.
//!
//! The inline `ctx.theme.background` derivation was UNSOUND for the v0.1
//! demo-app shape that never wires a `Signal<Theme>`: that app's
//! `ComputedStyle::root_default().background` is `Paint::Solid(transparent
//! black)`, so the old code cleared the damage region to TRANSPARENT, while
//! the full-frame whole-canvas clear used `clear_color()`'s
//! transparent-`>`-legacy-light fallback (`#F5F5F7`, opaque). The two paths
//! DISAGREED: a partial frame in a no-theme app left a transparent
//! damage-region seam against an otherwise-`#F5F5F7` canvas. Routing the
//! damage clear through `clear_color()` makes it byte-consistent with the
//! full-frame clear.
//!
//! # The two soundness properties this pins (the directive's (a) + (b))
//!
//! Driven through the PRODUCTION path: a `WidgetApp` (NO `Signal<Theme>`, so
//! `clear_color()` takes its transparent->legacy-light `#F5F5F7` fallback)
//! over the `HeadlessHarness`'s PERSISTENT Skia surface (the production
//! cross-frame surface model), under the SHIPPING DEFAULT partial-repaint
//! engagement (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` unset).
//!
//! - **(a) Off-damage content PERSISTS.** A clean leaf well outside the
//!   damage set keeps its frame-1 pixels on the frame-2 partial frame — the
//!   persistent surface is NOT whole-canvas-cleared, so untouched content is
//!   not erased to the background.
//!
//! - **(b) The cleared damage region is the OPAQUE app background, not
//!   transparent.** The dirtied leaf paints a SUB-rect of its bounds; when a
//!   signal toggles its painted band to a shorter height, the VACATED band
//!   (still inside the leaf's bounds, hence inside the damage clip) must be
//!   cleared to the opaque `#F5F5F7` `clear_color()` fallback — NOT left
//!   transparent (the old `ctx.theme.background` bug) and NOT left showing
//!   the stale frame-1 leaf color.
//!
//! These are REAL composited PIXELS read back off the surface, not a
//! recorded op-stream shape (AP#15: assert the observable, the final
//! pixels).
//!
//! # SEAM-TEST-TAXONOMY
//!
//! `cell=Phase5.8-FixA × L8; kind=painted-frame; mechanism=p58-07
//!  partial-repaint damage clear is sourced from clear_color() (opaque
//!  legacy-light fallback for a no-theme app), so the cleared damage region
//!  is the opaque app background AND off-damage content persists across the
//!  partial frame`.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;
use openapp_widget::{
    PaintCtx, Renderable, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution,
    Widget, WidgetApp, WidgetArena,
};

// LARGE viewport so each small leaf's damage set is far under the 80%
// full-repaint fall-through (`FULL_REPAINT_THRESHOLD`): each leaf is
// 60x60 = 3600px against 400x300 = 120000px (~3%).
const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// The opaque app-background `clear_color()` falls back to for a no-theme
/// `WidgetApp` (transparent `root_default().background` -> legacy-light).
const APP_BG: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

// ── The "near" (dirtied) leaf rect + its two painted-band heights. ──
const NEAR_RECT: (f32, f32, f32, f32) = (20.0, 20.0, 60.0, 60.0);
// Frame 1: the leaf fills its WHOLE 60px-tall bounds with a solid color.
// Frame 2 (after toggle): it paints only the TOP 20px, vacating the bottom
// 40px of its bounds — that vacated band is the (b) probe target.
const NEAR_TALL_BAND: f32 = 60.0;
const NEAR_SHORT_BAND: f32 = 20.0;
const NEAR_COLOR: Color = Color::rgba(0x20, 0x40, 0xE0, 0xFF);

// ── The "far" (clean, off-damage) leaf rect + color. ──
const FAR_RECT: (f32, f32, f32, f32) = (300.0, 220.0, 60.0, 60.0);
const FAR_COLOR: Color = Color::rgba(0xE0, 0x40, 0x20, 0xFF);

/// A leaf that fills the TOP `band` px of its bounds with a solid color and
/// leaves the rest unpainted. `band` is driven by a `Signal<f32>`, read in
/// `paint()` so a `set` both (a) dirties THIS leaf via the PaintOnly edge and
/// (b) changes the painted region (shrinking it vacates the lower band).
struct BandLeaf {
    band: Signal<f32>,
    color: Color,
}
impl BandLeaf {
    fn new(band: f32, color: Color) -> Self {
        Self {
            band: Signal::new(band),
            color,
        }
    }
}
impl Renderable for BandLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let band = self.band.get();
        let painted = openapp_geo::space::Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: band.min(bounds.size.height),
            },
        };
        ctx.painter.fill_rect(painted, &Paint::Solid(self.color));
    }
}
impl Widget for BandLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BandLeaf"
    }
}

/// A fixed-size leaf that fills its whole bounds with a solid color. The
/// off-damage persistence probe.
struct SolidLeaf {
    color: Color,
}
impl Renderable for SolidLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.color));
    }
}
impl Widget for SolidLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SolidLeaf"
    }
}

/// Structural root that places its two leaves at explicit absolute rects via
/// the post-solve `structural_placement` hook. Paints NOTHING itself, so the
/// only backdrop is the runtime's `clear_color()` clear — exactly the surface
/// `p58-07` governs. NO `Style` override, so it carries no theme background:
/// `clear_color()` takes its legacy-light fallback.
struct Root {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

fn px_to_rect(t: (f32, f32, f32, f32)) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    openapp_geo::space::Rect::new(t.0, t.1, t.2, t.3)
}

// SEAM-TEST-TAXONOMY: cell=Phase5.8-FixA × L8; kind=painted-frame; mechanism=p58-07 partial-repaint damage clear sourced from clear_color() — off-damage content persists AND the cleared (vacated) damage band is the opaque app background #F5F5F7, not transparent (the old ctx.theme.background bug) and not the stale leaf color
#[test]
fn partial_repaint_damage_clear_is_opaque_app_bg_and_off_damage_persists() {
    common::on_main(|| {
        // The harness's `tick()` engages the production partial-repaint gate
        // when `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is unset (the shipping
        // default). We do NOT touch the env here: the default is exactly the
        // engaged path `p58-07` governs. (If a sibling test in this binary set
        // it, that would only DISABLE partial repaint, which falls back to the
        // whole-canvas clear — that path also uses `clear_color()`, so the (b)
        // probe stays valid; the (a) persistence probe is the one that needs
        // the engaged default, and the default-unset env gives it.)
        assert!(
            openapp_paint::partial_repaint_engaged(),
            "fixture precondition: partial repaint must be engaged (the shipping default with \
             OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT unset) for this witness to exercise the \
             p58-07 damage-region clear path"
        );

        let near = BandLeaf::new(NEAR_TALL_BAND, NEAR_COLOR);
        let near_band = near.band.clone();
        let far = SolidLeaf { color: FAR_COLOR };

        let root = || {
            WidgetApp::root(Root {
                inline: vec![Box::new(near), Box::new(far)],
                ids: Vec::new(),
                rects: vec![px_to_rect(NEAR_RECT), px_to_rect(FAR_RECT)],
            })
        };
        // NO `Signal<Theme>` wired — `clear_color()` takes its transparent->
        // legacy-light `#F5F5F7` fallback. This is the exact no-theme demo-app
        // shape whose partial frame the old `ctx.theme.background` derivation
        // cleared to TRANSPARENT.
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = VIEWPORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // ── Frame 1: full first paint — both leaves drawn, whole canvas
        //    established. A few ticks so first-frame registration side-effects
        //    settle and the persistent surface holds the steady state.
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Capture the FAR leaf's pixels at frame 1 (the persistence baseline)
        // + confirm the NEAR leaf filled its FULL band (incl. its lower 40px).
        let far_probe = (
            (FAR_RECT.0 + FAR_RECT.2 * 0.5) as u32,
            (FAR_RECT.1 + FAR_RECT.3 * 0.5) as u32,
        );
        let far_px_frame1 = harness.pixel_at(far_probe.0, far_probe.1);
        assert!(
            px_close(
                far_px_frame1,
                [FAR_COLOR.r(), FAR_COLOR.g(), FAR_COLOR.b(), 0xFF],
                3
            ),
            "fixture/vacuity: the FAR leaf must paint its color on frame 1; got {far_px_frame1:?}"
        );

        // The lower band of the NEAR leaf (y in [40,80) of the leaf bounds) is
        // painted with NEAR_COLOR on frame 1 (band = 60 = full height).
        let near_lower_probe = (
            (NEAR_RECT.0 + NEAR_RECT.2 * 0.5) as u32,
            (NEAR_RECT.1 + NEAR_SHORT_BAND + 10.0) as u32, // y = 20 + 20 + 10 = 50
        );
        let near_lower_frame1 = harness.pixel_at(near_lower_probe.0, near_lower_probe.1);
        assert!(
            px_close(
                near_lower_frame1,
                [NEAR_COLOR.r(), NEAR_COLOR.g(), NEAR_COLOR.b(), 0xFF],
                3
            ),
            "fixture/vacuity: the NEAR leaf's lower band must be its color on frame 1 (full \
             band); got {near_lower_frame1:?} at {near_lower_probe:?}"
        );

        // ── Frame 2: shrink ONLY the near leaf's painted band via the signal-
        //    write path (the honest single-widget dirty mechanism). This both
        //    dirties exactly the near leaf and vacates the lower 40px of its
        //    bounds.
        near_band.set(NEAR_SHORT_BAND);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── (a) Off-damage content PERSISTS. ──
        // The FAR leaf is well outside the near leaf's damage set; its pixels
        // must be byte-identical to frame 1 (the persistent surface was NOT
        // whole-canvas-cleared).
        let far_px_frame2 = harness.pixel_at(far_probe.0, far_probe.1);
        assert_eq!(
            far_px_frame2, far_px_frame1,
            "[p58-07 (a) persistence] the FAR off-damage leaf at {far_probe:?} must keep its \
             frame-1 pixels across the partial frame (frame1={far_px_frame1:?} \
             frame2={far_px_frame2:?}). If they differ, the persistent surface was \
             whole-canvas-cleared under the engaged default — the flicker class p58-07's clear \
             must NOT introduce."
        );

        // ── (b) The cleared (vacated) damage band is the OPAQUE app bg. ──
        // The near leaf no longer paints its lower 40px band, but that band is
        // inside its bounds -> inside the damage clip, so the clear runs there.
        // The clear color is `clear_color()` = opaque `#F5F5F7`. The OLD
        // `ctx.theme.background` derivation cleared it to TRANSPARENT (this
        // no-theme app's `root_default().background` is transparent-black
        // Solid) — that would read back NOT-#F5F5F7 (either the stale leaf
        // color if no clear reached it, or transparent black).
        let vacated_probe = near_lower_probe; // same lower-band pixel
        let vacated_px = harness.pixel_at(vacated_probe.0, vacated_probe.1);
        assert!(
            px_close(vacated_px, APP_BG, 8),
            "[p58-07 (b) clear color] the VACATED damage band at {vacated_probe:?} must be the \
             OPAQUE app background {APP_BG:?} (clear_color()'s transparent->legacy-light \
             fallback), got {vacated_px:?}. If it is the STALE leaf color {NEAR_COLOR:?}, the \
             damage clear did not reach the vacated band; if it is transparent/black, the OLD \
             `ctx.theme.background` derivation cleared the damage region to TRANSPARENT (the \
             no-theme app's root_default background) instead of routing through clear_color() — \
             the exact unsoundness p58-07 fixed."
        );
        // Belt-and-braces: the vacated band must be OPAQUE (alpha 0xFF). A
        // transparent (alpha 0) band is the upstream defect even before any
        // present-time alpha drop.
        assert_eq!(
            vacated_px[3], 0xFF,
            "[p58-07 (b)] the vacated damage band must be OPAQUE (alpha 0xFF); got alpha \
             0x{:02X}. Transparent here is the old ctx.theme.background bug.",
            vacated_px[3]
        );

        // ── Non-vacuity: the near leaf's TOP band still paints its color
        //    (the damage region genuinely repainted; the frame was not a
        //    no-op).
        let near_top_probe = (
            (NEAR_RECT.0 + NEAR_RECT.2 * 0.5) as u32,
            (NEAR_RECT.1 + 5.0) as u32, // y = 25, inside the surviving top 20px band
        );
        let near_top_px = harness.pixel_at(near_top_probe.0, near_top_probe.1);
        assert!(
            px_close(
                near_top_px,
                [NEAR_COLOR.r(), NEAR_COLOR.g(), NEAR_COLOR.b(), 0xFF],
                3
            ),
            "[p58-07 vacuity] the near leaf's surviving TOP band at {near_top_probe:?} must still \
             paint its color (proves the partial frame ran); got {near_top_px:?}"
        );

        openapp_widgets_testkit::dump(
            &mut // Diagnostic dump on the happy path for visual confirmation.
        harness,
            "seam_p58_07_partial_repaint_clear_color_sound/p58_07_partial_clear_ok",
        )
        .expect("scenario dump");
    });
}

/// `true` if `a` matches `b` within `tol` on every channel.
fn px_close(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= tol)
}
