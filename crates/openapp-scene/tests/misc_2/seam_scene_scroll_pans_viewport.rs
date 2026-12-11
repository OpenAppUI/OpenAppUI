//! Behavioral witness — `SceneView::handle` maps `UiEvent::Scroll` to a
//! viewport PAN (ARCHITECTURE.md §10.3 "Scroll -> pan viewport"). This is the
//! behavioral companion to the `spec_red` C17 source-presence guard
//! (`spec_red_arch_s10_scene_1.rs::sceneview_handle_maps_scroll_to_viewport`).
//!
//! Conventions pinned here (so they are intentional, not accidental):
//!   - Scroll pans the viewport by the NEGATED delta, so scrolling down/right
//!     reveals content below/right (content shifts up/left on screen) —
//!     matching `ScrollArea`'s wheel direction (`scroll.rs` `scroll_by`).
//!   - The pan is SCREEN-space (zoom-independent): a 50px scroll moves the pan
//!     50px at any zoom (`pan_by` adds the delta to `pan` directly).
//!   - A zero-delta scroll is `Ignored` (no spurious viewport write).
//!
//! The other `ViewportGestures` behaviours — `Cmd+Scroll -> zoom`, the
//! plain-scroll remap, pinch, and rotation — are covered by
//! `seam_scene_gesture_map.rs`; this file pins only the DEFAULT plain-scroll
//! → pan path those build on.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::Point;
use openapp_platform::{EventResult, UiEvent};
use openapp_scene::{SceneView, Viewport};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, Widget};

/// Dispatch a `UiEvent::Scroll` through the production `SceneView::handle`.
/// Mirrors the `EventCtx::new` test-construction path from
/// `seam_gate_11_scene_view_forwards_handle.rs`.
fn dispatch_scroll(view: &SceneView<RectNode>, delta_x: f32, delta_y: f32) -> EventResult {
    let scope = SignalScope::new();
    let mut interception = InterceptionStack::new();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
    let ev = UiEvent::Scroll {
        phase: openapp_platform::ScrollPhase::Moved,
        pos: Point::new(0.0, 0.0),
        delta_x,
        delta_y,
        modifiers: Default::default(),
    };
    view.handle(&mut ctx, &ev)
}

#[test]
fn scroll_pans_viewport_by_negated_delta() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let r = dispatch_scroll(&view, 30.0, 20.0);
        assert_eq!(r, EventResult::Handled, "a non-zero scroll must be Handled");
        let pan = view.viewport_peek().pan();
        assert!(
            (pan.x - (-30.0)).abs() < 1e-4 && (pan.y - (-20.0)).abs() < 1e-4,
            "scroll must pan the viewport by the NEGATED delta (scroll down/right \
             reveals content below/right); got pan={pan:?}, expected (-30, -20)"
        );
    });
}

#[test]
fn scroll_pan_is_screen_space_zoom_independent() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.set_viewport(Viewport::IDENTITY.with_zoom(openapp_scene::Zoom::new(2.0)));
        let before = view.viewport_peek().pan();
        dispatch_scroll(&view, 0.0, 50.0);
        let after = view.viewport_peek().pan();
        assert!(
            (after.y - before.y - (-50.0)).abs() < 1e-4,
            "scroll pan must be SCREEN-space (zoom-independent): a 50px scroll moves \
             pan by -50px regardless of zoom; before={before:?} after={after:?}"
        );
    });
}

#[test]
fn zero_delta_scroll_is_ignored() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            dispatch_scroll(&view, 0.0, 0.0),
            EventResult::Ignored,
            "a zero-delta scroll must be Ignored (no spurious viewport write)"
        );
    });
}
