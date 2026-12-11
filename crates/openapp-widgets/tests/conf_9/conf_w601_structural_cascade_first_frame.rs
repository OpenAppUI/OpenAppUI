//! Actual first-frame structural cascade transport in ordinary and scroll roots.
#![cfg(all(feature = "__test-support", feature = "skia"))]
use openapp_geo::{
    space::{Committed, Rect},
    LayoutDirection, Size, WidgetId,
};
use openapp_signals::Signal;
use openapp_style::{ComputedStyle, ThemeSpec};
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Styled, Widget, WidgetArena};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[derive(Default)]
struct Seen {
    layout: RefCell<Option<ComputedStyle>>,
    structural: RefCell<Vec<ComputedStyle>>,
    prepared: Cell<usize>,
    first_prepare_count: Cell<Option<usize>>,
}
struct Probe {
    inner: openapp_widgets::TabPanel<usize>,
    seen: Rc<Seen>,
}
impl Sizable for Probe {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        self.inner.sizing()
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        self.inner.sizing_mut()
    }
}
impl Renderable for Probe {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.inner.paint(ctx, bounds)
    }
}
impl Widget for Probe {
    fn type_name(&self) -> &'static str {
        "StructuralCascadeProbe"
    }
    fn register_children(&mut self, a: &mut WidgetArena) {
        self.inner.register_children(a)
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        self.inner.children(out)
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.inner.forget_child(id)
    }
    fn mount(&self, m: &openapp_widget::MountCtx<'_>) {
        self.inner.mount(m)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        self.inner.style_properties()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.inner.layout_style()
    }
    fn layout_style_resolved(&self, c: &ComputedStyle) -> openapp_widget::LayoutStyle {
        *self.seen.layout.borrow_mut() = Some(c.clone());
        self.inner.layout_style_resolved(c)
    }
    fn content_floor(&self) -> Option<openapp_widget::ContentFloor> {
        self.inner.content_floor()
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.inner.geometry()
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, b: Rect<Committed>) {
        self.seen.prepared.set(self.seen.prepared.get() + 1);
        self.inner.prepare_geometry(ctx, b)
    }
    fn structural_placement(
        &self,
        d: LayoutDirection,
        c: &ComputedStyle,
        size: Size,
        children: &[openapp_widget::SolvedChild],
    ) -> Option<openapp_widget::StructuralPlacement> {
        if self.seen.first_prepare_count.get().is_none() {
            self.seen
                .first_prepare_count
                .set(Some(self.seen.prepared.get()));
        }
        assert_eq!(
            self.seen.layout.borrow().as_ref(),
            Some(c),
            "actual declaration and placement cascades must agree exactly"
        );
        self.seen.structural.borrow_mut().push(c.clone());
        let placement = self.inner.structural_placement(d, c, size, children);
        if let Some(p) = &placement {
            for child in &p.children {
                if !child.hidden {
                    assert!(
                        child.rect.origin.y > 0.0,
                        "real tab band must reserve space above its body"
                    );
                    assert_eq!(child.rect.size.width, 300.0);
                    assert!((child.rect.origin.y + child.rect.size.height - 200.0).abs() < 0.001);
                }
            }
        }
        placement
    }
}
#[test]
fn first_frame_scoped_font_spacing_reaches_structural_callbacks_before_prepare() {
    crate::common::on_main(|| {
        for scroll in [false, true] {
            let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
            let seen = Rc::new(Seen::default());
            let mut spacing = ThemeSpec::light().resolve().spacing.clone();
            spacing.xl = 24.0;
            let scope =
                rt.scope_run(|| Signal::new(ThemeSpec::light().with_spacing(spacing.clone())));
            let font = rt.scope_run(|| Signal::new(25.0f32));
            let root = rt.scope_run(|| {
                let probe = Probe {
                    inner: openapp_widgets::tab_panel(Signal::new(0usize))
                        .tab(0, "Tab", openapp_widgets::container())
                        .width(300.0)
                        .height(200.0),
                    seen: seen.clone(),
                };
                let body = openapp_widgets::with_theme(
                    scope.clone(),
                    openapp_widgets::container()
                        .font_size(font.clone())
                        .body(probe),
                );
                if scroll {
                    Box::new(openapp_widgets::scroll_area(body)) as Box<dyn Widget>
                } else {
                    Box::new(body) as Box<dyn Widget>
                }
            });
            let (id, _) = rt.insert_dyn_scoped(root);
            rt.set_root(id);
            let viewport = Size {
                width: 400.0,
                height: 300.0,
            };
            rt.tick(
                &[],
                viewport,
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            assert_eq!(
                seen.first_prepare_count.get(),
                Some(0),
                "first structural solve cannot depend on prior prepare"
            );
            let first = seen
                .structural
                .borrow()
                .last()
                .cloned()
                .expect("actual structural path must run");
            assert_eq!(first.font_size, 25.0);
            assert_eq!(first.spacing.xl, 24.0);
            let count = seen.structural.borrow().len();
            let prepared = seen.prepared.get();
            rt.tick(
                &[],
                viewport,
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            assert_eq!(
                seen.structural.borrow().len(),
                count,
                "idle frame performs no structural work"
            );
            assert_eq!(
                seen.prepared.get(),
                prepared,
                "idle frame performs no preparation"
            );
            spacing.xl = 32.0;
            scope.set(ThemeSpec::light().with_spacing(spacing));
            font.set(31.0);
            rt.tick(
                &[],
                viewport,
                &mut openapp_paint::test_support::MockPainter::new(),
            );
            let current = seen.structural.borrow().last().cloned().unwrap();
            assert!(
                seen.structural.borrow().len() > count,
                "real changed inputs must re-place"
            );
            assert_eq!(current.font_size, 31.0);
            assert_eq!(current.spacing.xl, 32.0);
        }
    });
}
