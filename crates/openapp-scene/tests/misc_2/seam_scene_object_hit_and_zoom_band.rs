//! Two readers on the view itself:
//!
//! - `SceneView::hit_test_scene_object` answers for the topmost node at the
//!   point, the node a press there would reach. A decoration on top covers the
//!   object below it: the answer is `None`, not the object underneath.
//! - `SceneView::zoom_bounds` reads the zoom band the view clamps into, the
//!   same value its handle reads.

#![forbid(unsafe_code)]

use crate::common::on_main;
use openapp_geo::space::{Local, Point, Rect};
use openapp_scene::{
    SceneNode, SceneNodeId, SceneNodeSemantics, SceneView, ViewportGestures, ZoomBounds,
};
use openapp_widget::{PaintCtx, Renderable, Widget};

/// A 100×100 square at the scene origin: an object when it has an id, a
/// decoration when it has none.
struct Square {
    id: Option<SceneNodeId>,
    z: i32,
}
impl Renderable for Square {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<openapp_geo::space::Committed>) {}
}
impl Widget for Square {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Square"
    }
}
impl SceneNode for Square {
    fn scene_semantics(&self) -> Option<SceneNodeSemantics> {
        self.id.map(|id| SceneNodeSemantics::new(id, "square"))
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 100.0, 100.0)
    }
    fn z_index(&self) -> i32 {
        self.z
    }
}

const INSIDE: Point<Local> = Point::new(50.0, 50.0);
const OUTSIDE: Point<Local> = Point::new(500.0, 500.0);

#[test]
fn the_topmost_object_at_the_point_is_the_answer() {
    on_main(|| {
        let view = SceneView::with_nodes(vec![
            Square {
                id: Some(SceneNodeId(1)),
                z: 0,
            },
            Square {
                id: Some(SceneNodeId(2)),
                z: 1,
            },
        ]);
        assert_eq!(view.hit_test_scene_object(INSIDE), Some(SceneNodeId(2)));
        assert_eq!(view.hit_test_scene_object(OUTSIDE), None);
    });
}

#[test]
fn a_decoration_on_top_covers_the_object_below_it() {
    on_main(|| {
        let view = SceneView::with_nodes(vec![
            Square {
                id: Some(SceneNodeId(1)),
                z: 0,
            },
            Square { id: None, z: 1 },
        ]);
        assert_eq!(view.hit_test_scene_object(INSIDE), None);
    });
}

#[test]
fn a_decoration_below_does_not_hide_the_object_on_top() {
    on_main(|| {
        let view = SceneView::with_nodes(vec![
            Square { id: None, z: 0 },
            Square {
                id: Some(SceneNodeId(1)),
                z: 1,
            },
        ]);
        assert_eq!(view.hit_test_scene_object(INSIDE), Some(SceneNodeId(1)));
    });
}

#[test]
fn the_view_reads_its_zoom_band() {
    on_main(|| {
        let stock: SceneView<Square> = SceneView::new();
        assert_eq!(stock.zoom_bounds(), ZoomBounds::default());
        assert_eq!(stock.zoom_bounds(), stock.view_handle().zoom_bounds());

        let band = ZoomBounds::new(0.5, 2.0);
        let view: SceneView<Square> =
            SceneView::new().gestures(ViewportGestures::default().zoom_bounds(band));
        assert_eq!(view.zoom_bounds(), band);
        assert_eq!(view.zoom_bounds(), view.view_handle().zoom_bounds());

        let wider = ZoomBounds::new(0.25, 4.0);
        view.view_handle().set_zoom_bounds(wider);
        assert_eq!(view.zoom_bounds(), wider);
    });
}
