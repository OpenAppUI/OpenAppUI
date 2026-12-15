//! Owner-checked local drawing under the currently active runtime canvas map.
use crate::{GeometryBinding, GeometryBounds, PaintCtx};
use openapp_geo::space::{Committed, Rect};
pub use openapp_paint::LocalPaintScope;

/// Explicit detached/export paint permission paired with one geometry binding.
/// The fixture supplies the provenance required to paint a prepared detached
/// surface; it does not grant permission to reuse another node’s geometry.
#[derive(Clone)]
pub struct DetachedPaintFixture {
    binding: GeometryBinding,
}
impl DetachedPaintFixture {
    /// Create explicit detached ownership for this binding.
    pub fn new(mut binding: GeometryBinding) -> Self {
        assert!(
            binding.owner.is_none(),
            "mounted geometry cannot become a detached paint fixture"
        );
        assert!(
            binding.paint_fixture.is_none(),
            "detached binding already belongs to a paint fixture"
        );
        binding.paint_fixture = Some(openapp_paint::PaintOwnerKey::unique());
        Self { binding }
    }
    /// Read the fixture binding without changing its owner.
    pub fn binding(&self) -> GeometryBinding {
        self.binding.clone()
    }
    /// Paint only this fixture node's body, preserving the supplied allocation.
    /// Test-only: composites do not recurse and no after-children hook is implied.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn paint_body(&self, ctx: &mut PaintCtx<'_>, widget: &dyn crate::Widget) {
        let bounds = self
            .binding
            .bounds
            .get()
            .expect("detached paint bounds are unpublished");
        let token = self
            .binding
            .paint_fixture
            .as_ref()
            .expect("fixture identity")
            .clone();
        let _owner = ctx.paint_owner.enter(Some(token));
        ctx.paint_fixture_body(widget, bounds);
    }
    /// Paint a leaf under this fixture's explicit owner and resolved allocation.
    /// No recursive composite walk or root declaration clamp is entered.
    pub fn paint_leaf(&self, ctx: &mut PaintCtx<'_>, widget: &dyn crate::Widget) {
        let bounds = self
            .binding
            .bounds
            .get()
            .expect("detached paint bounds are unpublished");
        let token = self
            .binding
            .paint_fixture
            .as_ref()
            .expect("fixture identity")
            .clone();
        let _owner = ctx.paint_owner.enter(Some(token));
        ctx.paint_explicit_allocation(widget, bounds);
    }
    /// Dispatch a fixture under its explicit owner identity.
    pub fn paint(&self, ctx: &mut PaintCtx<'_>, widget: &dyn crate::Widget) {
        let bounds = self
            .binding
            .bounds
            .get()
            .expect("detached paint bounds are unpublished");
        let token = self
            .binding
            .paint_fixture
            .as_ref()
            .expect("fixture identity")
            .clone();
        let _owner = ctx.paint_owner.enter(Some(token));
        ctx.paint_explicit_allocation(widget, bounds);
    }
}

/// Drawing context for a local callback or inline scene node. The borrowed
/// style/theme are the enclosing paint's live values, not another style source.
/// No native painter, mutable arena, mounted lifecycle or window-damage door.
pub struct LocalPaintCtx<'scope, 'backend> {
    /// Enclosing paint painter; borrowed for this callback only.
    pub painter: &'scope mut LocalPaintScope<'backend>,
    /// Enclosing paint theme; borrowed for this callback only.
    pub theme: &'scope openapp_style::ComputedStyle,
    /// Enclosing paint scale factor; borrowed for this callback only.
    pub scale_factor: f32,
    /// Enclosing paint direction; borrowed for this callback only.
    pub direction: openapp_geo::LayoutDirection,
    /// Enclosing paint target; borrowed for this callback only.
    pub target: crate::PaintTarget,
    app_theme: &'scope openapp_style::Theme,
    window: Option<openapp_platform::WindowId>,
}
impl LocalPaintCtx<'_, '_> {
    /// Read the enclosing resolved application theme.
    pub fn app_theme(&self) -> &openapp_style::Theme {
        self.app_theme
    }
    /// Receiving window for screen paint; Print has no window capability.
    pub fn window_id(&self) -> Option<openapp_platform::WindowId> {
        self.window
    }
}
impl PaintCtx<'_> {
    fn local_entry(
        &self,
        geometry: &GeometryBounds,
    ) -> (openapp_paint::PaintOwnerKey, Rect<Committed>) {
        let binding = geometry
            .paint_binding()
            .expect("local paint geometry is unbound");
        let key = if let Some(owner) = &binding.owner {
            owner.paint_key()
        } else {
            binding
                .paint_fixture
                .clone()
                .expect("local paint requires an explicit detached fixture")
        };
        let bounds = geometry
            .peek()
            .expect("local paint geometry is unpublished");
        (key, bounds)
    }
    /// Draw in this owner's local frame. The canonical origin is installed once;
    /// existing ancestor transforms and scroll are neither copied nor replayed.
    pub fn with_local<R>(
        &mut self,
        geometry: &GeometryBounds,
        draw: impl FnOnce(&mut LocalPaintScope<'_>) -> R,
    ) -> R {
        let (key, bounds) = self.local_entry(geometry);
        self.paint_owner
            .with_local(self.painter, &key, bounds.origin, draw)
    }
    /// Enter checked local drawing with the enclosing style and theme.
    pub fn with_local_ctx<R>(
        &mut self,
        geometry: &GeometryBounds,
        draw: impl FnOnce(&mut LocalPaintCtx<'_, '_>) -> R,
    ) -> R {
        let (key, bounds) = self.local_entry(geometry);
        self.with_local_ctx_at(key, bounds.origin, draw)
    }
    fn with_local_ctx_at<R>(
        &mut self,
        key: openapp_paint::PaintOwnerKey,
        origin: openapp_geo::space::Point<Committed>,
        draw: impl FnOnce(&mut LocalPaintCtx<'_, '_>) -> R,
    ) -> R {
        let window = (self.target == crate::PaintTarget::Screen).then(|| self.window_id());
        let theme = &self.theme;
        // A refcount bump: the painter borrow below is disjoint from the theme.
        let app_theme = self.app_theme_handle();
        let scale_factor = self.scale_factor;
        let direction = self.direction;
        let target = self.target;
        self.paint_owner
            .with_local(self.painter, &key, origin, |painter| {
                draw(&mut LocalPaintCtx {
                    painter,
                    theme,
                    app_theme: &app_theme,
                    scale_factor,
                    direction,
                    target,
                    window,
                })
            })
    }
}

/// Allocation of the current inline rendering delegation. Only PaintCtx may
/// construct it from the actual clamped argument; it is never a widget cache.
pub(crate) struct DetachedPaintState {
    pub(crate) bounds: Rect<Committed>,
    pub(crate) owner: openapp_paint::PaintOwnerKey,
}

/// Borrowed geometry for an explicitly prepared transient rendering fragment.
/// This capability exists only inside its owner's explicit leaf allocation.
/// It cannot be constructed by callers or retained beyond the borrowed context.
///
/// ```compile_fail
/// use openapp_widget::DetachedPaintFrame;
/// fn forge() { let _ = DetachedPaintFrame {}; }
/// ```
/// ```compile_fail
/// use openapp_widget::DetachedPaintFrame;
/// use openapp_geo::space::{Committed, Point};
/// fn twice(frame: DetachedPaintFrame<'_>, point: Point<Committed>) {
///     frame.to_committed(point);
/// }
/// ```
/// ```compile_fail
/// use openapp_widget::{DetachedPaintFrame, PaintCtx};
/// fn retain(ctx: &PaintCtx<'_>) -> DetachedPaintFrame<'static> {
///     ctx.detached_frame().unwrap()
/// }
/// ```
pub struct DetachedPaintFrame<'scope> {
    pub(crate) state: &'scope DetachedPaintState,
    pub(crate) authority: &'scope openapp_paint::PaintAuthority,
}
impl DetachedPaintFrame<'_> {
    /// Actual local extent; no origin or mounted identity is invented.
    pub fn local(&self) -> Rect<openapp_geo::space::Local> {
        self.authority.assert_current(&self.state.owner);
        Rect::new(
            0.0,
            0.0,
            self.state.bounds.size.width,
            self.state.bounds.size.height,
        )
    }
    /// Place local ink in this scoped fragment allocation.
    pub fn to_committed_rect(&self, rect: Rect<openapp_geo::space::Local>) -> Rect<Committed> {
        self.to_committed_rect_with_offset(rect, 0.0, 0.0)
    }
    /// Preserve animation's offset-before-local placement order.
    pub fn to_committed_rect_with_offset(
        &self,
        rect: Rect<openapp_geo::space::Local>,
        dx: f32,
        dy: f32,
    ) -> Rect<Committed> {
        self.authority.assert_current(&self.state.owner);
        crate::frame::local_rect_to_committed(rect, self.state.bounds.origin, dx, dy)
    }
    /// Place already reflected artwork without reflecting its content again.
    pub fn to_committed_visual_rect(
        &self,
        rect: Rect<openapp_geo::space::Visual>,
    ) -> Rect<Committed> {
        self.authority.assert_current(&self.state.owner);
        crate::frame::visual_rect_to_committed(rect, self.state.bounds.origin)
    }
    /// Localize a committed point within this exact transient allocation.
    pub fn to_local(
        &self,
        point: openapp_geo::space::Point<Committed>,
    ) -> openapp_geo::space::Point<openapp_geo::space::Local> {
        self.authority.assert_current(&self.state.owner);
        crate::frame::committed_to_local(point, self.state.bounds.origin)
    }
    /// Invert this fragment's own committed allocation exactly once.
    pub fn to_local_rect(&self, rect: Rect<Committed>) -> Rect<openapp_geo::space::Local> {
        self.authority.assert_current(&self.state.owner);
        crate::frame::committed_rect_to_local(rect, self.state.bounds.origin)
    }

    /// Place this fragment's local ink in its actual committed allocation.
    /// Existing canvas transforms remain untouched and apply during drawing.
    pub fn to_committed(
        &self,
        point: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> openapp_geo::space::Point<Committed> {
        self.authority.assert_current(&self.state.owner);
        crate::frame::local_to_committed(point, self.state.bounds.origin)
    }
}
impl PaintCtx<'_> {
    /// Borrow the current explicit transient frame, or None outside delegation.
    /// A raw context without mounted/fixture authority cannot create this frame.
    pub fn detached_frame(&self) -> Option<DetachedPaintFrame<'_>> {
        let state = self.detached_paint_frame.as_ref()?;
        self.paint_owner.assert_current(&state.owner);
        Some(DetachedPaintFrame {
            state,
            authority: &self.paint_owner,
        })
    }
}

impl PaintCtx<'_> {
    /// Enter the same closed local context for an explicitly scoped transient.
    ///
    /// # Panics
    ///
    /// Outside an explicit leaf allocation (no detached paint frame is open).
    pub fn with_detached_local_ctx<R>(
        &mut self,
        draw: impl FnOnce(&mut LocalPaintCtx<'_, '_>) -> R,
    ) -> R {
        let state = self
            .detached_paint_frame
            .as_ref()
            .expect("transient drawing requires an explicit leaf allocation");
        let key = state.owner.clone();
        let origin = state.bounds.origin;
        self.with_local_ctx_at(key, origin, draw)
    }
    /// Draw local transient content only inside an existing owner-authorized
    /// explicit leaf allocation. This never accepts an unbound mounted handle.
    ///
    /// # Panics
    ///
    /// Outside an explicit leaf allocation (no detached paint frame is open).
    pub fn with_detached_local<R>(
        &mut self,
        draw: impl FnOnce(&mut LocalPaintScope<'_>) -> R,
    ) -> R {
        let state = self
            .detached_paint_frame
            .as_ref()
            .expect("transient drawing requires an explicit leaf allocation");
        self.paint_owner
            .with_local(self.painter, &state.owner, state.bounds.origin, draw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use openapp_geo::{
        space::{Local, Point},
        Affine,
    };
    use openapp_paint::{Image, Paragraph, Path, Shadow, Stroke};
    use openapp_paint::{Paint, Painter};
    struct Probe {
        map: Affine,
        stack: Vec<Affine>,
        painted: Vec<(f32, f32)>,
        operations: Vec<&'static str>,
    }
    impl openapp_paint::PainterSealForTest for Probe {}
    impl Painter for Probe {
        fn save(&mut self) {
            self.stack.push(self.map);
            self.operations.push("save");
        }
        fn restore(&mut self) {
            self.map = self.stack.pop().unwrap();
            self.operations.push("restore");
        }
        fn translate(&mut self, x: f32, y: f32) {
            self.map = self.map.compose(Affine::translate(x, y));
            self.operations.push("translate");
        }
        fn scale(&mut self, x: f32, y: f32) {
            self.map = self.map.compose(Affine::scale(x, y));
        }
        fn rotate(&mut self, _: f32) {
            unimplemented!()
        }
        fn concat(&mut self, m: Affine) {
            self.map = self.map.compose(m);
        }
        fn clip_rect(&mut self, _: Rect<Committed>) {}
        fn clip_rrect(&mut self, _: Rect<Committed>, _: f32) {}
        fn fill_rect(&mut self, r: Rect<Committed>, _: &Paint) {
            let p = self.map.transform_point(r.origin);
            self.painted.push((p.x, p.y));
            self.operations.push("fill");
        }
        fn fill_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint) {}
        fn stroke_rect(&mut self, _: Rect<Committed>, _: &Paint, _: &Stroke) {}
        fn stroke_rrect(&mut self, _: Rect<Committed>, _: f32, _: &Paint, _: &Stroke) {}
        fn fill_path(&mut self, _: &Path, _: &Paint) {}
        fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
        fn fill_circle(&mut self, _: Point<Committed>, _: f32, _: &Paint) {}
        fn draw_paragraph(&mut self, _: &dyn Paragraph, _: Point<Committed>) {}
        fn draw_image(&mut self, _: &Image, _: Rect<Committed>) {}
        fn push_layer(&mut self, _: f32) {}
        fn pop_layer(&mut self) {}
        fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
    }
    struct Draw(GeometryBounds);
    impl crate::Renderable for Draw {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect<Committed>) {
            ctx.with_local(&self.0, |p| {
                p.fill_local_rect(
                    Rect::new(7.0, 9.0, 2.0, 3.0),
                    openapp_paint::Color::rgb(1, 2, 3),
                )
            });
        }
    }
    impl crate::Widget for Draw {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    #[test]
    fn actual_scope_preserves_outer_transform_and_refuses_other_fixture() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_signals::Signal;
            let make = || {
                DetachedPaintFixture::new(GeometryBinding::detached(
                    Signal::new(Some(Rect::<Committed>::new(10.0, 20.0, 80.0, 60.0))).read_only(),
                    Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                ))
            };
            let fixture = make();
            let other = make();
            let geometry = GeometryBounds::default();
            geometry.bind_geometry(fixture.binding());
            let wrong = GeometryBounds::default();
            wrong.bind_geometry(other.binding());
            let arena = crate::WidgetArena::new();
            // Fixture id: isolated explicit detached paint fixture, not a runtime node.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let outer = Affine::scale(2.0, 3.0).compose(Affine::translate(-4.0, -5.0));
            let mut painter = Probe {
                map: outer,
                stack: Vec::new(),
                painted: Vec::new(),
                operations: Vec::new(),
            };
            let mut ctx = PaintCtx::new(
                &mut painter,
                openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light()),
                1.0,
                id,
                &arena,
            );
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || fixture.paint(&mut ctx, &Draw(wrong))
            ))
            .is_err());
            assert!(
                ctx.paint_owner.current().is_none(),
                "failed fixture restores owner"
            );
            fixture.paint(&mut ctx, &Draw(geometry));
            assert!(
                ctx.paint_owner.current().is_none(),
                "successful fixture restores owner"
            );
            // Same exact established outer map, one canonical-origin translation.
            drop(ctx);
            let expected = outer.transform_point(Point::<Committed>::new(17.0, 29.0));
            assert_eq!(painter.painted, vec![(expected.x, expected.y)]);
            assert_eq!(
                painter.operations,
                vec!["save", "translate", "fill", "restore"]
            );
            assert!(painter.stack.is_empty());
            assert_eq!(painter.map, outer);
        });
    }

    type BodyModeObservations = std::rc::Rc<std::cell::RefCell<Vec<(bool, Rect<Committed>)>>>;
    struct BodyModeProbe {
        seen: BodyModeObservations,
        child: bool,
    }
    impl crate::Renderable for BodyModeProbe {
        fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
            assert_eq!(
                ctx.detached_frame()
                    .expect("authorized explicit allocation")
                    .local()
                    .size,
                bounds.size
            );
            self.seen
                .borrow_mut()
                .push((ctx.detached_frame().is_some(), bounds));
            ctx.with_detached_local(|p| {
                p.fill_local_rect(
                    Rect::new(0.0, 0.0, 2.0, 2.0),
                    openapp_paint::Color::rgb(0, 0, 0),
                )
            });
            if self.child && ctx.detached_frame().is_some() {
                let child = Self {
                    seen: self.seen.clone(),
                    child: false,
                };
                ctx.paint_explicit_allocation(&child, Rect::new(70.0, 90.0, 8.0, 8.0));
            }
        }
    }
    impl crate::Widget for BodyModeProbe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
        fn layout_style(&self) -> crate::LayoutStyle {
            crate::LayoutStyle {
                width: Some(openapp_style::Dimension::Px(10.0)),
                height: Some(openapp_style::Dimension::Px(12.0)),
                ..Default::default()
            }
        }
    }
    #[test]
    fn explicit_body_fixture_preserves_literal_allocation_and_explicit_nested_leaves() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_signals::Signal;
            let bounds = Rect::new(20.0, 30.0, 80.0, 60.0);
            let fixture = DetachedPaintFixture::new(GeometryBinding::detached(
                Signal::new(Some(bounds)).read_only(),
                Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
            let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let widget = BodyModeProbe {
                seen: seen.clone(),
                child: false,
            };
            let arena = crate::WidgetArena::new();
            // Fixture id: explicit unmounted fixture identity.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            let mut painter = openapp_paint::test_support::MockPainter::new();
            let mut ctx = PaintCtx::new(
                &mut painter,
                openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light()),
                1.0,
                id,
                &arena,
            );
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || ctx.paint_fixture_body(&widget, bounds)
                ))
                .is_err(),
                "a raw context cannot mint fixture authority"
            );
            assert!(seen.borrow().is_empty());
            fixture.paint_body(&mut ctx, &widget);
            assert_eq!(
                &*seen.borrow(),
                &[(true, bounds)],
                "body mode preserves the literal allocation"
            );
            assert!(ctx.detached_frame().is_none());
            assert!(ctx.paint_owner.current().is_none());
            let widget = BodyModeProbe {
                seen: seen.clone(),
                child: true,
            };
            fixture.paint(&mut ctx, &widget);
            assert_eq!(
                &*seen.borrow(),
                &[
                    (true, bounds),
                    (true, bounds),
                    (true, Rect::new(70.0, 90.0, 8.0, 8.0))
                ]
            );
            assert!(ctx.detached_frame().is_none());
            assert!(ctx.paint_owner.current().is_none());
            let wrong = GeometryBounds::default();
            let other = DetachedPaintFixture::new(GeometryBinding::detached(
                Signal::new(Some(bounds)).read_only(),
                Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
            wrong.bind_geometry(other.binding());
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || fixture.paint_body(&mut ctx, &Draw(wrong))
            ))
            .is_err());
            assert!(ctx.detached_frame().is_none());
            assert!(ctx.paint_owner.current().is_none());
            let missing = DetachedPaintFixture::new(GeometryBinding::detached(
                Signal::new(None).read_only(),
                Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || missing.paint_body(&mut ctx, &widget)
            ))
            .is_err());
            assert_eq!(
                seen.borrow().len(),
                3,
                "unpublished fixture executes no body"
            );
        });
    }
    struct TransientProbe {
        seen: std::rc::Rc<std::cell::RefCell<Vec<Point<Committed>>>>,
        child: Option<bool>,
        panic_after_draw: bool,
    }
    impl crate::Renderable for TransientProbe {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect<Committed>) {
            let point = ctx
                .detached_frame()
                .expect("transient frame")
                .to_committed(Point::<Local>::new(2.0, 3.0));
            self.seen.borrow_mut().push(point);
            ctx.painter.fill_rect(
                Rect::new(point.x, point.y, 1.0, 1.0),
                &Paint::Solid(openapp_paint::Color::rgb(1, 2, 3)),
            );
            if let Some(panic_child) = self.child {
                let child = TransientProbe {
                    seen: self.seen.clone(),
                    child: None,
                    panic_after_draw: panic_child,
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ctx.paint_explicit_allocation(&child, Rect::new(70.0, 90.0, 8.0, 8.0))
                }));
                assert_eq!(result.is_err(), panic_child);
                self.seen
                    .borrow_mut()
                    .push(
                        ctx.detached_frame()
                            .unwrap()
                            .to_committed(Point::<Local>::new(2.0, 3.0)),
                    );
            }
            assert!(!self.panic_after_draw, "intentional child unwind");
        }
    }
    impl crate::Widget for TransientProbe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    #[test]
    fn transient_frame_replaces_nested_allocation_and_restores_after_unwind() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_signals::Signal;
            for panic_child in [false, true] {
                let fixture = DetachedPaintFixture::new(GeometryBinding::detached(
                    Signal::new(Some(Rect::<Committed>::new(10.0, 20.0, 80.0, 60.0))).read_only(),
                    Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
                ));
                let arena = crate::WidgetArena::new();
                // Fixture id: isolated explicit detached fixture, not an arena node.
                let id =
                    openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(0x7111).unwrap());
                let outer = Affine::scale(2.0, 3.0).compose(Affine::translate(-4.0, -5.0));
                let mut painter = Probe {
                    map: outer,
                    stack: Vec::new(),
                    painted: Vec::new(),
                    operations: Vec::new(),
                };
                let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
                let root = TransientProbe {
                    seen: seen.clone(),
                    child: Some(panic_child),
                    panic_after_draw: false,
                };
                let mut ctx = PaintCtx::new(
                    &mut painter,
                    openapp_style::ComputedStyle::root_default(),
                    1.0,
                    id,
                    &arena,
                );
                assert!(ctx.detached_frame().is_none());
                fixture.paint(&mut ctx, &root);
                assert!(
                    ctx.detached_frame().is_none(),
                    "outer allocation must leave the context"
                );
                assert!(ctx.paint_owner.current().is_none());
                assert_eq!(
                    *seen.borrow(),
                    vec![
                        Point::new(12.0, 23.0),
                        Point::new(72.0, 93.0),
                        Point::new(12.0, 23.0)
                    ]
                );
                drop(ctx);
                assert_eq!(
                    painter.map, outer,
                    "frame projection never alters the canvas map"
                );
                assert_eq!(painter.painted, vec![(16.0, 54.0), (136.0, 264.0)]);
                assert!(
                    painter.operations.iter().all(|op| *op == "fill"),
                    "no extra origin translation"
                );
            }
        });
    }
    struct RefusalProbe;
    impl crate::Renderable for RefusalProbe {
        fn paint(&self, ctx: &mut PaintCtx<'_>, _: Rect<Committed>) {
            let frame = ctx.detached_frame().expect("explicit frame");
            let wrong = ctx
                .paint_owner
                .enter(Some(openapp_paint::PaintOwnerKey::unique()));
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || frame.to_committed(Point::<Local>::ZERO)
            ))
            .is_err());
            drop(wrong);
            assert_eq!(
                frame.to_committed(Point::<Local>::ZERO),
                Point::new(10.0, 20.0)
            );
        }
    }
    impl crate::Widget for RefusalProbe {
        fn intrinsic_size(&self, _: &crate::MeasureCtx<'_>) -> Option<crate::IntrinsicSize> {
            Some(crate::IntrinsicSize::new(Default::default()))
        }
        fn style_properties(&self) -> Option<&crate::StyleProps> {
            None
        }
    }
    #[test]
    fn transient_frame_requires_existing_and_still_current_authority() {
        crate::runtime::tests_support::on_main(|| {
            use openapp_signals::Signal;
            let arena = crate::WidgetArena::new();
            // Fixture id: explicit fixture refusal, not a runtime node.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(0x7112).unwrap());
            let mut painter = Probe {
                map: Affine::IDENTITY,
                stack: Vec::new(),
                painted: Vec::new(),
                operations: Vec::new(),
            };
            let mut ctx = PaintCtx::new(
                &mut painter,
                openapp_style::ComputedStyle::root_default(),
                1.0,
                id,
                &arena,
            );
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                || ctx.paint_explicit_allocation(&RefusalProbe, Rect::new(10.0, 20.0, 30.0, 40.0))
            ))
            .is_err());
            assert!(ctx.detached_frame().is_none());
            let fixture = DetachedPaintFixture::new(GeometryBinding::detached(
                Signal::new(Some(Rect::<Committed>::new(10.0, 20.0, 30.0, 40.0))).read_only(),
                Signal::new(openapp_geo::LayoutDirection::Ltr).read_only(),
            ));
            fixture.paint(&mut ctx, &RefusalProbe);
            assert!(ctx.detached_frame().is_none());
        });
    }
}
