//! The shared fixture follows one theme/cascade/state/prepare/paint pipeline.
use crate::common::on_main;
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::MockPainter;
use openapp_paint::Color;
use openapp_style::Theme;
use openapp_widget::{GeometryCtx, PaintCtx, Renderable, Sizable, Styled, Widget};
use openapp_widgets_testkit::{paint_prepared_fixture, PaintFixture};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq)]
struct Observation {
    bounds: Rect,
    font: f32,
    spacing: f32,
    ink: Color,
    dark: bool,
    bits: openapp_widget::PseudoBits,
    scale: f32,
}
struct PipelineProbe {
    child: Box<dyn Widget>,
    seen: Rc<RefCell<Vec<Observation>>>,
}
impl Renderable for PipelineProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert_eq!(
            self.seen.borrow().len(),
            1,
            "the same widget must prepare before paint"
        );
        self.seen.borrow_mut().push(Observation {
            bounds,
            font: ctx.theme.font_size,
            spacing: ctx.theme.letter_spacing,
            ink: ctx.theme.ink(ctx.app_theme()),
            dark: ctx.app_theme().is_dark(),
            bits: ctx.arena.pseudo_state_bits(ctx.widget_id()),
            scale: ctx.scale_factor,
        });
        ctx.paint_explicit_allocation(self.child.as_ref(), bounds);
    }
}
impl Widget for PipelineProbe {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.child.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.child.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.child.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.child.as_ref().style_properties()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.child.as_ref().layout_style()
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.seen.borrow_mut().push(Observation {
            bounds,
            font: ctx.theme.font_size,
            spacing: ctx.theme.letter_spacing,
            ink: ctx.theme.ink(ctx.app_theme),
            dark: ctx.app_theme.is_dark(),
            bits: ctx.arena.pseudo_state_bits(ctx.widget_id()),
            scale: ctx.scale_factor,
        });
        ctx.prepare_detached(self.child.as_ref(), bounds);
    }
}

#[test]
fn shared_fixture_prepares_and_paints_one_theme_cascade_and_pseudo_state() {
    on_main(|| {
        for theme in [Theme::light(), Theme::dark()] {
            let seen = Rc::new(RefCell::new(Vec::new()));
            let declared_font = theme.type_scale.body * 2.0;
            let inherited_spacing = 1.5;
            let probe = PipelineProbe {
                child: Box::new(
                    openapp_widgets::text("coherent")
                        .font_size(declared_font)
                        .width(70.0)
                        .height(40.0),
                ),
                seen: seen.clone(),
            };
            let bits = openapp_widget::pseudo::FOCUS | openapp_widget::pseudo::HOVER;
            let fixture = PaintFixture::new(&theme)
                .scale_factor(2.0)
                .pseudo_state(bits)
                .inherited(|style| style.letter_spacing = inherited_spacing);
            let mut painter = MockPainter::new();
            paint_prepared_fixture(
                (
                    &probe,
                    openapp_geo::space::Rect::new(7.0, 9.0, 120.0, 80.0),
                    &fixture,
                ),
                &mut painter,
            );
            let observations = seen.borrow();
            assert_eq!(
                observations.len(),
                2,
                "one preparation and one paint of this instance"
            );
            assert_eq!(
                observations[0], observations[1],
                "both phases use exactly the same resolved inputs"
            );
            assert_eq!(
                observations[0],
                Observation {
                    bounds: Rect::new(7.0, 9.0, 70.0, 40.0),
                    font: declared_font,
                    spacing: inherited_spacing,
                    ink: theme.on_background,
                    dark: theme.is_dark(),
                    bits,
                    scale: 2.0,
                }
            );
            assert!(
                painter
                    .calls
                    .iter()
                    .any(|call| call.paragraph_origin().is_some()),
                "the actual child paints"
            );
        }
    });
}

struct DetachedWidgetProbe {
    order: Rc<RefCell<Vec<&'static str>>>,
    bounds: Rect,
    theme: Theme,
}
impl Widget for DetachedWidgetProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert_eq!(
            (
                ctx.viewport.origin.x,
                ctx.viewport.origin.y,
                ctx.viewport.size
            ),
            (self.bounds.origin.x, self.bounds.origin.y, self.bounds.size),
            "ordinary geometry receives the fixture viewport"
        );
        assert_eq!(bounds, self.bounds);
        self.order.borrow_mut().extend(["viewport", "prepare"]);
    }
}
impl Renderable for DetachedWidgetProbe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert_eq!(
            &*self.order.borrow(),
            &["viewport", "prepare"],
            "detached widget preparation must precede paint"
        );
        assert_eq!(bounds, self.bounds);
        assert_eq!(ctx.theme.ink(ctx.app_theme()), self.theme.on_background);
        assert_eq!(ctx.app_theme().is_dark(), self.theme.is_dark());
        assert_eq!(
            ctx.arena.pseudo_state_bits(ctx.widget_id()),
            openapp_widget::pseudo::FOCUS
        );
        self.order.borrow_mut().push("paint");
    }
}
#[test]
fn shared_fixture_uses_the_ordinary_detached_widget_preparation_protocol() {
    on_main(|| {
        let theme = Theme::dark();
        let order = Rc::new(RefCell::new(Vec::new()));
        let bounds = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 100.0);
        let overlay = DetachedWidgetProbe {
            order: order.clone(),
            bounds,
            theme: theme.clone(),
        };
        let fixture = PaintFixture::new(&theme).pseudo_state(openapp_widget::pseudo::FOCUS);
        paint_prepared_fixture((&overlay, bounds, &fixture), &mut MockPainter::new());
        assert_eq!(&*order.borrow(), &["viewport", "prepare", "paint"]);
    });
}

#[test]
fn shared_fixture_preserves_mounted_runtime_geometry_and_ink() {
    on_main(|| {
        let mut runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::from_raw(
            std::num::NonZeroU64::new(309).unwrap(),
        ));
        let (id, _) = runtime
            .arena_mut()
            .insert(Box::new(openapp_widgets::text("mounted fixture")));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 200.0,
            height: 50.0,
        });
        let mut painter = MockPainter::new();
        paint_prepared_fixture(&mut runtime, &mut painter);
        assert!(
            painter
                .calls
                .iter()
                .any(|call| call.paragraph_origin().is_some()),
            "mounted fixture must traverse the real runtime paint protocol"
        );
    });
}
