//! CONFORMANCE — `docs/ARCHITECTURE.md` §3.3 (SceneNode) — `scene_hit_test()`.
//!
//! §3.3 L558-562 asserts:
//!
//! > Custom hit-test for non-rectangular shapes (circles, polygons,
//! > bezier-curve connectors). Default uses the AABB scene_bounds.
//! > fn scene_hit_test(&self, point: Point) -> bool {
//! >     self.scene_bounds().contains(point)
//! > }
//!
//! Two CONFORMANT (GREEN) pins:
//!
//!  1. DEFAULT behavior — a node that does NOT override `scene_hit_test`
//!     hit-tests by AABB containment of its `scene_bounds`. A screen point
//!     inside the bounds hits the node; a point outside misses.
//!
//!  2. CUSTOM OVERRIDE is honored — a node that overrides `scene_hit_test`
//!     to a NON-rectangular shape (a disc) is hit only inside that shape:
//!     a point inside the AABB but outside the disc (a rect corner) MISSES,
//!     proving SceneView routes through the overridden `scene_hit_test` and
//!     not the AABB fallback.
//!
//! The public `SceneView::hit_test_window_point` is the closest-compiling
//! observable surface (it returns the topmost hit node index, applying the
//! viewport + per-node inverse transforms before calling `scene_hit_test`).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};
use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size};
use openapp_paint::{Color, Paint};
use openapp_scene::{SceneNode, SceneView};
use openapp_widget::{PaintCtx, Renderable, Widget};

// CONFORMANCE §3.3 L561-562 — DEFAULT scene_hit_test == AABB containment.
#[test]
fn default_scene_hit_test_is_aabb_containment() {
    on_main(|| {
        // RectNode does NOT override scene_hit_test → exercises the trait
        // default `self.scene_bounds().contains(point)`. Identity viewport.
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(10.0, 10.0, 30.0, 30.0));

        // Interior point (25,25) is inside rect(10,10,30,30) → hits node 0.
        assert_eq!(
            view.hit_test_window_point(Point::new(25.0, 25.0)),
            Some(0),
            "§3.3: the default scene_hit_test must accept a point inside scene_bounds."
        );

        // Exterior point (60,60) is outside the rect → no hit.
        assert_eq!(
            view.hit_test_window_point(Point::new(60.0, 60.0)),
            None,
            "§3.3: the default scene_hit_test must reject a point outside scene_bounds."
        );
    });
}

/// A circular scene node whose `scene_bounds` is the bounding box of a
/// disc, but whose `scene_hit_test` is OVERRIDDEN to the disc itself.
/// Center (50,50), radius 20 → scene_bounds = rect(30,30,40,40).
struct DiscNode {
    cx: f32,
    cy: f32,
    r: f32,
}

impl Renderable for DiscNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for DiscNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.r * 2.0,
            height: self.r * 2.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for DiscNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        ctx.painter.fill_rect(
            Rect {
                origin: Point::new(self.cx - self.r, self.cy - self.r),
                size: Size {
                    width: self.r * 2.0,
                    height: self.r * 2.0,
                },
            },
            &Paint::Solid(Color::rgba(0x00, 0xA0, 0x00, 0xFF)),
        );
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        Rect {
            origin: Point::new(self.cx - self.r, self.cy - self.r),
            size: Size {
                width: self.r * 2.0,
                height: self.r * 2.0,
            },
        }
    }
    // OVERRIDDEN: disc containment, not AABB.
    fn scene_hit_test(&self, point: openapp_geo::space::Point<openapp_geo::space::Local>) -> bool {
        let dx = point.x - self.cx;
        let dy = point.y - self.cy;
        dx * dx + dy * dy <= self.r * self.r
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
}

// CONFORMANCE §3.3 L558-559 — a CUSTOM scene_hit_test override is honored.
#[test]
fn custom_scene_hit_test_override_is_honored_for_non_rectangular_shape() {
    on_main(|| {
        // Disc at (50,50) r=20 → AABB rect(30,30,40,40). Identity viewport.
        let view: crate::common::SceneFixture<DiscNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(DiscNode {
            cx: 50.0,
            cy: 50.0,
            r: 20.0,
        });

        // Center (50,50) is inside the disc → hits.
        assert_eq!(
            view.hit_test_window_point(Point::new(50.0, 50.0)),
            Some(0),
            "§3.3: a point at the disc center must hit the custom-shaped node."
        );

        // AABB corner (32,32): inside scene_bounds rect(30,30,40,40), but
        // OUTSIDE the disc (distance from center = sqrt(18²+18²)≈25.5 > 20).
        // The AABB default would HIT here; the custom override must MISS —
        // proving SceneView routes through the overridden scene_hit_test.
        assert_eq!(
            view.hit_test_window_point(Point::new(32.0, 32.0)),
            None,
            "§3.3: a point inside the AABB but outside the custom hit shape must MISS — \
             SceneView must call the overridden scene_hit_test, not the AABB fallback."
        );
    });
}
