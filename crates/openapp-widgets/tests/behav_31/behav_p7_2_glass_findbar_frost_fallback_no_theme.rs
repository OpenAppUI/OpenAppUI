//! **Phase 7.2 — G6 safety floor, re-anchored by card `single-channel-roles`:
//! a `.no_theme()` find bar takes the SAME glass-material path as a themed
//! window, and its backdrop reaches a non-split store as an OPAQUE frost cover
//! through the PAINTER's degrade — never a translucent op.**
//!
//! Contract (one sentence, so nobody re-adds a widget-level detector): the
//! find bar backdrop is `glass_rrect` whenever the theme's `surface` role is
//! opaque, and the FB3 opaque-cover floor lives in the painter —
//! `Painter::glass_rrect` paints opaque frost unless `overlay_phase_engaged()`.
//!
//! # History
//!
//! Before the card, `ComputedStyle` carried a copy of the `surface` role that
//! stayed TRANSPARENT in a `.no_theme()` window, and the find bar used that as
//! an "unthemed" detector: it skipped the glass op and filled its own opaque
//! `FALLBACK_BACKDROP_COLOR` slab, which this seam pinned as a `FillRrect`. The
//! role now comes from the theme only (a `.no_theme()` window reads the stock
//! light theme), so the widget-level branch is gone; the only remaining
//! non-glass arm guards a theme whose `surface` TOKEN is fully transparent.
//!
//! # Observable (AP#15 — the real production paint path)
//!
//! 1. Mount a FindBar overlay in a `WidgetApp::new(...).no_theme()` window and
//!    drive `Runtime::paint` into a `MockPainter` (a single-target recorder:
//!    the overlay phase never engages).
//! 2. The backdrop op at the bar rect (radius `theme.radius.xl`) must be a
//!    `GlassRrect` — the same material path as a themed window.
//! 3. That exact op, painted through a real raster Skia painter (non-split),
//!    must cover fully opaque (`common::glass_degrade_is_opaque`).
//!
//! # Mutations that flip this RED
//!
//! * Re-add a widget-level "unthemed" branch that routes `.no_theme()` to its
//!   own fill → step 2 finds no `GlassRrect` → RED.
//! * Make the Skia body's non-engaged degrade translucent (drop the
//!   `tint.with_alpha(0xFF)` frost) → step 3 → RED.
//!
//! # DO NOT delete / DO NOT `#[ignore]`
//!
//! Registry: see `docs/build/phase7.2-glass/INDEX.md` (gap G6).

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::Painter;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, FindBarController, UiEvent, WindowConfig, WindowId};
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The bar backdrop's distinctive corner radius (`find_bar.rs:1403`
/// `theme.radius.xl` since w3-02). The search/replace fields are CAPSULES
/// (`Rect::capsule_radius`); decoration strokes (magnifier /
/// chevron / close ×) use `thick * 0.5` (sub-2px) radii. So the
/// radius-10 op (the glass material or the floor fill) uniquely identifies
/// the backdrop slab.
fn backdrop_corner_radius() -> f32 {
    openapp_style::RadiusScale::baseline().xl
}

/// Bar-anchoring constants mirroring `find_bar.rs` (BAR_WIDTH=400,
/// MARGIN=12, BAR_HEIGHT=36 — phase6.7 UI-polish rounds 4/6). Used only
/// as a cross-check on the located backdrop rect; the radius match above
/// is the primary selector.
const BAR_WIDTH: f32 = 400.0;
const MARGIN: f32 = 12.0;
const BAR_HEIGHT: f32 = 36.0;

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// Stub root — the bar paints as a runtime overlay, so the root content
/// is irrelevant to the sampled backdrop op. (Mirrors the `StubRoot` in
/// `p4_9_8_nt_floor_fallback_legibility.rs`.)
struct StubRoot;
impl Renderable for StubRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for StubRoot {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn type_name(&self) -> &'static str {
        "StubRoot"
    }
}

/// Expected anchored backdrop rect for the 600×400 viewport (top-right
/// corner, 12px margin). Used as a secondary cross-check.
fn expected_bar_rect() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(VIEWPORT.width - BAR_WIDTH - MARGIN, MARGIN),
        size: Size {
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
        },
    }
}

/// **G6 SAFETY SEAM.** Under `.no_theme()` the find-bar backdrop recorded on
/// the real overlay paint pass is the glass op, and the production painter
/// degrades it to an opaque cover on a non-split target.
#[test]
fn no_theme_findbar_backdrop_is_glass_degraded_to_opaque_frost() {
    on_main(|| {
        // The phase6.7 embedded search `TextField` drains into the arena
        // (`insert_dyn` → `register_text_model` → live `Caret`), which
        // needs openapp-text's text-model factory installed (token >= 1,
        // SA49) or `from_token` panics. The umbrella `openapp::WidgetApp`
        // auto-installs both in production via `install_default_factories`;
        // this raw `openapp_widget::WidgetApp` test provisions by hand,
        // mirroring `p4_9_8_nt_floor_fallback_legibility.rs`.
        openapp_text::caret::install_default_text_model_registry_factory();

        // `.no_theme()` opt-out — the window reads the stock light theme's
        // opaque `surface` role, so the backdrop is the glass material.
        let mut app = WidgetApp::new(|| WidgetApp::root(StubRoot))
            .with_find_bar(openapp_widgets::find_bar_surface)
            .no_theme();
        assert!(
            app.theme_explicitly_disabled(),
            "PRE: .no_theme() must flip the opt-out. If this fails the \
             opt-out plumbing changed — a SETUP failure, NOT the G6 \
             safety-floor assertion."
        );
        let main_handle = empty_window_handle_for_test_support(WindowId::MAIN);
        let cfg = WindowConfig::default().title("p7-2-g6-frost-fallback");
        app.window_created(WindowId::MAIN, &cfg, &main_handle);

        // Surface the FindBar via its per-window controller (the Cmd+F
        // production path), then drain + settle.
        let controller: FindBarController = main_handle.find_bar();
        controller.show();
        // NOTE: HeadlessHarness is deliberately NOT used — we need the raw
        // Runtime to paint into a MockPainter (to read the Paint VARIANT,
        // not pixels). Drain the Show command + settle by hand via the app.
        let _ = app.on_event(WindowId::MAIN, &UiEvent::FocusGained);
        // Two runtime layouts settle the surfaced overlay geometry.
        {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered by window_created");
            rt.layout(VIEWPORT);
            rt.layout(VIEWPORT);
        }

        // The FindBar must be surfaced BEFORE we assert on its backdrop —
        // otherwise the overlay paint pass records nothing (setup failure).
        assert!(
            app.runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered")
                .find_bar_mut()
                .is_some(),
            "PRE: controller.show() + FocusGained drain must surface the find \
             bar so its overlay paint pass runs. A missing bar is a SETUP \
             failure, NOT the G6 safety-floor assertion."
        );

        // Drive the PRODUCTION overlay paint pass into the spy painter.
        let calls: Vec<PaintCall> = {
            let rt = app
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime registered");
            let mut painter = MockPainter::new();
            rt.paint(&mut painter as &mut dyn Painter);
            painter.calls
        };

        // Locate the BACKDROP op at the backdrop's distinctive radius.
        let backdrop = calls
            .iter()
            .find(|c| match c {
                PaintCall::Material { radius, .. } | PaintCall::FillRrect { radius, .. } => {
                    (*radius - backdrop_corner_radius()).abs() < 0.01
                }
                _ => false,
            })
            .expect(
                "the .no_theme() find-bar overlay paint pass must record a radius-10 \
                 backdrop op (CORNER_RADIUS); its absence means the overlay pass did \
                 not run — a SETUP failure.",
            );
        let PaintCall::Material {
            rect: backdrop_rect,
            params,
            ..
        } = backdrop
        else {
            panic!(
                "a .no_theme() find bar must take the SAME glass-material path as \
                 a themed window (the theme's `surface` role is opaque); got \
                 {backdrop:?} — a widget-level \"unthemed\" branch is back. The \
                 FB3 opaque-cover floor lives in the painter, not the widget."
            );
        };

        // Secondary cross-check: the backdrop anchors to the viewport top-right.
        let expected = expected_bar_rect();
        assert_eq!(
            *backdrop_rect, expected,
            "the located radius-10 backdrop must anchor at the bar rect \
             {expected:?} (top-right, 12px margin). Got {backdrop_rect:?}."
        );

        // G6 SAFETY FLOOR: on a non-split target the production painter
        // degrades this exact op to a FULLY OPAQUE frost cover, so a repaint
        // fully covers prior pixels on a retaining store (the bar contributes
        // no damage rect — this cover is the ONLY thing hiding prior-frame
        // glyphs).
        assert!(
            common::glass_degrade_is_opaque(params),
            "G6 SAFETY FLOOR: the .no_theme() find-bar backdrop {params:?} must \
             reach a non-split store as a FULLY-OPAQUE frost cover through the \
             painter's `glass_rrect` degrade (opaque unless \
             `overlay_phase_engaged()`)."
        );
    });
}
