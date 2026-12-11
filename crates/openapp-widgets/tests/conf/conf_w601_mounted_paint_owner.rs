//! Actual runtime paint authority, including non-primary receiving windows.
#![cfg(all(feature = "__test-support", feature = "skia"))]
use openapp_geo::{
    space::{Committed, Local, Rect},
    Size,
};
use openapp_paint::{test_support::MockPainter, Color, Paint};
use openapp_platform::WindowId;
use openapp_widget::{GeometryMount, PaintCtx, Renderable, Runtime, Widget};
use std::{cell::Cell, rc::Rc};

struct WindowProbe {
    inner: openapp_widgets::CustomPaint,
    window: WindowId,
    seen: Rc<Cell<bool>>,
}
impl Renderable for WindowProbe {
    fn paint(&self, ctx: &mut PaintCtx<'_>, rect: Rect<Committed>) {
        assert_eq!(
            ctx.window_id,
            Some(self.window),
            "paint metadata names the actual receiving window"
        );
        assert_eq!(ctx.window_id(), self.window, "scoped window agrees");
        self.inner.paint(ctx, rect);
        self.seen.set(true);
    }
}
impl Widget for WindowProbe {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.inner.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.inner.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.inner.taffy_style_contribution()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<GeometryMount> {
        self.inner.geometry()
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.inner.layout_style()
    }
}

#[test]
fn actual_non_main_runtime_custom_paint_has_mounted_authority_and_receiving_window() {
    crate::common::on_main(|| {
        let window = WindowId::from_raw(std::num::NonZeroU64::new(40791).unwrap());
        let mut rt = Runtime::new(window);
        let seen = Rc::new(Cell::new(false));
        let draw_calls = Rc::new(Cell::new(0));
        let widget = rt.scope_run(|| {
            let calls = draw_calls.clone();
            WindowProbe {
                window,
                seen: seen.clone(),
                inner: openapp_widgets::custom_paint(
                    Size {
                        width: 40.0,
                        height: 30.0,
                    },
                    move |painter, size| {
                        calls.set(calls.get() + 1);
                        painter.fill_rect(
                            Rect::<Local>::new(0.0, 0.0, size.width, size.height),
                            &Paint::Solid(Color::rgb(17, 31, 79)),
                        );
                    },
                ),
            }
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(id);
        let mut painter = MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 160.0,
                height: 80.0,
            },
            &mut painter,
        );
        assert!(seen.get());
        assert_eq!(draw_calls.get(), 1);
        assert!(
            !painter.calls.is_empty(),
            "checked local callback must actually draw"
        );
    });
}

#[test]
fn actual_list_view_runtime_paints_transient_text_with_inherited_owner() {
    crate::common::on_main(|| {
        let mut rt = Runtime::new(WindowId::from_raw(
            std::num::NonZeroU64::new(40792).unwrap(),
        ));
        let list = rt.scope_run(|| {
            openapp_widgets::list_view(
                openapp_model::VecModel::from(vec!["mounted inline text".to_string()]),
                |label: &String, _| openapp_widgets::text(label.clone()),
            )
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(list));
        rt.set_root(id);
        let mut painter = MockPainter::new();
        rt.tick(
            &[],
            Size {
                width: 240.0,
                height: 100.0,
            },
            &mut painter,
        );
        assert!(
            painter
                .paragraph_records
                .iter()
                .any(|record| record.glyph_count > 0),
            "actual transient text must reach the painter, not merely avoid the owner guard"
        );
    });
}
