//! Behavioral witnesses for the `ViewportGestures` map (ARCHITECTURE.md §10.3).
//!
//! `SceneView::handle` consults `self.gestures` to map each recognised gesture
//! to a viewport action, applied through the clamped mutators. These pin the
//! map's behaviour end-to-end through the production `handle`:
//!   - accelerator-scroll zooms (the `Cmd+Scroll → zoom` headline), plain
//!     scroll pans, under the default map;
//!   - a remap (`plain_scroll: Zoom`) makes plain scroll zoom (the map/GIS case
//!     a disable-only bool could never express);
//!   - pinch zooms (default on, gated by `pinch_zoom`);
//!   - rotation is OFF by default and rotates only when `rotate_gesture` is on;
//!   - the knobs: `invert_pan`, `rotate_snap_deg`, `zoom_bounds`, curve symmetry.
//!
//! FALSE-GREEN GUARD: the accelerator cases use `Modifiers::ACCELERATOR` — the
//! virtual bit the platform layer sets — NOT a hand-built `{ cmd: true, .. }`,
//! which would leave `accelerator == false` and silently exercise the PAN path.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_platform::{EventResult, Modifiers, UiEvent};
use openapp_scene::{SceneView, ScrollAction, ViewportGestures, ZoomBounds, ZoomCurve};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};

const FOCAL: Point<openapp_geo::space::Committed> = Point::new(100.0, 50.0);

/// Dispatch one event through the production `SceneView::handle`.
fn dispatch(
    view: &SceneView<RectNode>,
    ev: &UiEvent<openapp_geo::space::Committed>,
) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    view.handle(&mut ctx, ev)
}

fn scroll(dx: f32, dy: f32, modifiers: Modifiers) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos: FOCAL,
        delta_x: dx,
        delta_y: dy,
        modifiers,
    }
}

fn magnify(delta: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Magnify {
        pos: FOCAL,
        delta,
        modifiers: Modifiers::NONE,
    }
}

fn rotate(delta_radians: f32) -> UiEvent<openapp_geo::space::Committed> {
    UiEvent::Rotate {
        pos: FOCAL,
        delta: delta_radians,
        modifiers: Modifiers::NONE,
        phase: openapp_platform::ScrollPhase::Moved,
    }
}

fn zoom_of(view: &SceneView<RectNode>) -> f32 {
    view.viewport_peek().zoom().get()
}

// ── Scroll: accelerator zooms, plain pans (default map) ─────────────────────

#[test]
fn accelerator_scroll_zooms_in_and_out() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Scroll UP (negative delta_y) with the accelerator held → zoom IN.
        assert_eq!(
            dispatch(&view, &scroll(0.0, -16.0, Modifiers::ACCELERATOR)),
            EventResult::Handled
        );
        assert!(
            zoom_of(&view) > 1.0,
            "Cmd/accelerator+scroll-up must zoom IN, got zoom={}",
            zoom_of(&view)
        );
        // Reset and scroll DOWN → zoom OUT.
        let view2: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        dispatch(&view2, &scroll(0.0, 16.0, Modifiers::ACCELERATOR));
        assert!(
            zoom_of(&view2) < 1.0,
            "accelerator+scroll-down must zoom OUT, got zoom={}",
            zoom_of(&view2)
        );
    });
}

#[test]
fn plain_scroll_pans_not_zooms_under_default_map() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // No modifier → plain_scroll == Pan: pan moves, zoom is untouched.
        assert_eq!(
            dispatch(&view, &scroll(30.0, 20.0, Modifiers::NONE)),
            EventResult::Handled
        );
        let vp = view.viewport_peek();
        assert!(
            (vp.pan().x - (-30.0)).abs() < 1e-4 && (vp.pan().y - (-20.0)).abs() < 1e-4,
            "plain scroll pans by the negated delta; got pan={:?}",
            vp.pan()
        );
        assert!(
            (vp.zoom().get() - 1.0).abs() < 1e-6,
            "plain scroll must NOT zoom under the default map; got zoom={}",
            vp.zoom().get()
        );
    });
}

#[test]
fn exponential_zoom_is_symmetric() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Zoom in by d then out by the same d → back to ~1.0 (Exponential curve).
        dispatch(&view, &scroll(0.0, -16.0, Modifiers::ACCELERATOR));
        dispatch(&view, &scroll(0.0, 16.0, Modifiers::ACCELERATOR));
        assert!(
            (zoom_of(&view) - 1.0).abs() < 1e-4,
            "exp() zoom must be direction-symmetric (in then equal out → 1.0); got {}",
            zoom_of(&view)
        );
    });
}

// ── Remap: plain scroll zooms (the map/GIS case) ────────────────────────────

#[test]
fn remap_plain_scroll_to_zoom() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(ViewportGestures::default().plain_scroll(ScrollAction::Zoom)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // PLAIN scroll (no modifier) now zooms — the remap a disable-only bool
        // could never express.
        dispatch(&view, &scroll(0.0, -16.0, Modifiers::NONE));
        assert!(
            zoom_of(&view) > 1.0,
            "with plain_scroll=Zoom, a plain scroll-up must zoom IN; got {}",
            zoom_of(&view)
        );
    });
}

#[test]
fn scroll_action_ignore_bubbles() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new()
                .gestures(ViewportGestures::default().plain_scroll(ScrollAction::Ignore)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            dispatch(&view, &scroll(10.0, 10.0, Modifiers::NONE)),
            EventResult::Ignored,
            "plain_scroll=Ignore must not consume the scroll (it bubbles)"
        );
        assert_eq!(view.viewport_peek(), openapp_scene::Viewport::IDENTITY);
    });
}

#[test]
fn invert_pan_flips_direction() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(ViewportGestures::default().invert_pan(true)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        dispatch(&view, &scroll(30.0, 20.0, Modifiers::NONE));
        let pan = view.viewport_peek().pan();
        assert!(
            (pan.x - 30.0).abs() < 1e-4 && (pan.y - 20.0).abs() < 1e-4,
            "invert_pan must pan WITH the delta (not negated); got pan={pan:?}"
        );
    });
}

#[test]
fn zoom_bounds_clamp_the_app_range() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(
                ViewportGestures::default()
                    .plain_scroll(ScrollAction::Zoom)
                    .zoom_bounds(ZoomBounds::new(0.5, 2.0)),
            ),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // A huge zoom-in scroll must cap at the app max (2.0), not the hard 10.0.
        dispatch(&view, &scroll(0.0, -10_000.0, Modifiers::NONE));
        assert!(
            (zoom_of(&view) - 2.0).abs() < 1e-4,
            "zoom_bounds must cap zoom at the app max 2.0; got {}",
            zoom_of(&view)
        );
    });
}

// ── Pinch (Magnify) ─────────────────────────────────────────────────────────

#[test]
fn pinch_zooms_by_default() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(dispatch(&view, &magnify(0.25)), EventResult::Handled);
        assert!(
            (zoom_of(&view) - 1.25).abs() < 1e-4,
            "pinch delta 0.25 must zoom by factor 1.25; got {}",
            zoom_of(&view)
        );
    });
}

#[test]
fn pinch_disabled_is_ignored() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(ViewportGestures::default().pinch_zoom(false)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            dispatch(&view, &magnify(0.25)),
            EventResult::Ignored,
            "pinch_zoom=false must ignore Magnify"
        );
        assert!(
            (zoom_of(&view) - 1.0).abs() < 1e-6,
            "zoom must be untouched"
        );
    });
}

// ── Rotation (default OFF — the user-specified default) ─────────────────────

#[test]
fn rotation_is_off_by_default() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            dispatch(&view, &rotate(0.5)),
            EventResult::Ignored,
            "rotate_gesture defaults OFF → Rotate is Ignored"
        );
        assert_eq!(
            view.viewport_peek().rotation(),
            0.0,
            "viewport rotation must be untouched when rotation is off"
        );
    });
}

#[test]
fn rotation_enabled_rotates() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(ViewportGestures::default().rotate_gesture(true)),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(dispatch(&view, &rotate(0.5)), EventResult::Handled);
        assert!(
            (view.viewport_peek().rotation() - 0.5).abs() < 1e-5,
            "with rotate_gesture on, a 0.5 rad Rotate must rotate by 0.5 rad; got {}",
            view.viewport_peek().rotation()
        );
    });
}

#[test]
fn rotation_snaps_to_step() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(
                ViewportGestures::default()
                    .rotate_gesture(true)
                    .rotate_snap_deg(Some(15.0)),
            ),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // A 20° rotation snaps to the nearest 15° multiple → 15°.
        dispatch(&view, &rotate(20.0_f32.to_radians()));
        let expected = 15.0_f32.to_radians();
        assert!(
            (view.viewport_peek().rotation() - expected).abs() < 1e-4,
            "20° must snap to 15°; got {} rad (expected {} rad)",
            view.viewport_peek().rotation(),
            expected
        );
    });
}

// ── Curve selection ─────────────────────────────────────────────────────────

#[test]
fn linear_curve_is_selectable() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new().gestures(
                ViewportGestures::default()
                    .plain_scroll(ScrollAction::Zoom)
                    .zoom_curve(ZoomCurve::Linear)
                    .zoom_rate(0.01),
            ),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        // Linear: factor = 1 - dy*rate = 1 - (-16)*0.01 = 1.16.
        dispatch(&view, &scroll(0.0, -16.0, Modifiers::NONE));
        assert!(
            (zoom_of(&view) - 1.16).abs() < 1e-4,
            "linear curve: scroll-up 16px at rate 0.01 → factor 1.16; got {}",
            zoom_of(&view)
        );
    });
}
