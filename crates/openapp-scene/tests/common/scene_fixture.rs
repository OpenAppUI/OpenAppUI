use super::{SceneNode, SceneView};
use openapp_widget::{PaintCtx, Widget};
/// Explicit detached scene owner for input and painting without an arena mount.
pub struct SceneFixture<N: SceneNode> {
    view: SceneView<N>,
    bounds:
        openapp_signals::Signal<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>,
    paint: openapp_widget::DetachedPaintFixture,
    _binding: openapp_widget::GeometryUnbind,
}
impl<N: SceneNode> SceneFixture<N> {
    pub fn new(
        view: SceneView<N>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) -> Self {
        let bounds = openapp_signals::Signal::new(Some(bounds));
        let direction = openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr);
        let paint = openapp_widget::DetachedPaintFixture::new(
            openapp_widget::GeometryBinding::detached(bounds.read_only(), direction.read_only()),
        );
        let binding = view
            .geometry()
            .expect("SceneView geometry")
            .bind(paint.binding());
        Self {
            view,
            bounds,
            paint,
            _binding: binding,
        }
    }
    /// Project through this fixture's exact live owner source (no copied rect).
    pub fn committed_point(
        &self,
        local: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
        let geometry = openapp_widget::GeometryBounds::default();
        geometry.bind(self.bounds.read_only());
        geometry.to_committed(local)
    }
    pub fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.bounds.set(Some(bounds));
        self.paint.paint(ctx, &self.view);
    }
}
impl<N: SceneNode> std::ops::Deref for SceneFixture<N> {
    type Target = SceneView<N>;
    fn deref(&self) -> &Self::Target {
        &self.view
    }
}

impl<N: SceneNode> std::ops::DerefMut for SceneFixture<N> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.view
    }
}

#[test]
fn a_bound_scene_cannot_borrow_an_unrelated_fixture_owner() {
    openapp_test_worker::on_main(|| {
        use openapp_geo::space::{Committed, Rect};
        use openapp_widget::{DetachedPaintFixture, GeometryBinding, WidgetArena};
        let view = SceneView::with_nodes(vec![super::FixtureProbeNode::rect(1.0, 2.0, 10.0, 10.0)]);
        let bounds =
            openapp_signals::Signal::new(Some(Rect::<Committed>::new(0.0, 0.0, 100.0, 100.0)));
        let direction = openapp_signals::Signal::new(openapp_geo::LayoutDirection::Ltr);
        let owner = DetachedPaintFixture::new(GeometryBinding::detached(
            bounds.read_only(),
            direction.read_only(),
        ));
        let _bound = view.geometry().unwrap().bind(owner.binding());
        let unrelated = DetachedPaintFixture::new(GeometryBinding::detached(
            bounds.read_only(),
            direction.read_only(),
        ));
        let arena = WidgetArena::new();
        let mut painter = openapp_paint::test_support::MockPainter::new();
        // Fixture id: isolated detached-owner refusal control.
        let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(0x51CE).unwrap());
        let mut ctx = PaintCtx::new(
            &mut painter,
            openapp_style::ComputedStyle::root_default(),
            1.0,
            id,
            &arena,
        );
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || unrelated.paint(&mut ctx, &view)
        ))
        .is_err());
        drop(ctx);
        assert!(
            painter.calls.is_empty(),
            "foreign owner is refused before drawing"
        );
    });
}
