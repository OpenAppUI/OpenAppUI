//! Auto structural own chrome is preferred content, distinct from its real-child floor.
use openapp_geo::space::{Committed, Local, Rect};
use openapp_geo::{Size, WidgetId};
use openapp_signals::Signal;
use openapp_style::ComputedStyle;
use openapp_widget::{
    AlignItems, ContentFloor, FlexDirection, FloorAxes, LayoutStyle, OwnSize, PaintCtx, Renderable,
    Runtime, StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget,
    WidgetArena,
};
use std::{cell::Cell, rc::Rc};

struct Body {
    width: Signal<f32>,
}
impl Renderable for Body {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Body {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.width.get(),
            height: 20.0,
        }))
    }
}
struct Chrome {
    preferred: Signal<f32>,
    body_width: Signal<f32>,
    calls: Rc<Cell<u32>>,
    child: Option<WidgetId>,
}
impl Renderable for Chrome {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Chrome {
    fn type_name(&self) -> &'static str {
        "AutoChromeProbe"
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = Some(
            arena
                .insert_dyn(Box::new(Body {
                    width: self.body_width.clone(),
                }))
                .0,
        );
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default().with_min_height(20.0.into())
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::structural(
            OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn content_floor(&self) -> Option<ContentFloor> {
        Some(ContentFloor::sequence(
            FlexDirection::Column,
            0.0,
            FloorAxes::CrossOnly,
            self.child,
        ))
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let preferred = self.preferred.get();
        let calls = self.calls.clone();
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                {
                    calls.set(calls.get() + 1);
                    Size {
                        width: width.map_or(preferred, |w| preferred.min(w.max(0.0))),
                        height: 0.0,
                    }
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
    fn structural_placement(
        &self,
        _: openapp_geo::LayoutDirection,
        _: &ComputedStyle,
        own: Size,
        _: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        Some(
            StructuralPlacement::new(
                self.child
                    .into_iter()
                    .map(|id| {
                        StructuralChildPlacement::new(
                            id,
                            Rect::<Local>::new(0.0, 0.0, self.body_width.get(), 20.0),
                        )
                    })
                    .collect(),
            )
            .with_own_size(Size {
                width: own.width,
                height: 20.0,
            }),
        )
    }
}
struct Host {
    pending: Option<Chrome>,
    child: Option<WidgetId>,
}
impl Renderable for Host {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Host {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child = Some(arena.insert_dyn(Box::new(self.pending.take().unwrap())).0);
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.child);
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}
fn fixture(preferred: f32) -> (Runtime, Signal<f32>, Rc<Cell<u32>>, Signal<f32>) {
    let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
    let value = rt.scope_run(|| Signal::new(preferred));
    let calls = Rc::new(Cell::new(0));
    let body_width = rt.scope_run(|| Signal::new(80.0));
    let root = rt.scope_run(|| Host {
        pending: Some(Chrome {
            preferred: value.clone(),
            body_width: body_width.clone(),
            calls: calls.clone(),
            child: None,
        }),
        child: None,
    });
    let root = rt.arena_mut().insert_dyn(Box::new(root)).0;
    rt.set_root(root);
    (rt, value, calls, body_width)
}
fn settle(rt: &mut Runtime, width: f32) -> Rect<Committed> {
    for _ in 0..4 {
        rt.drain_pending_signal_dirty();
        rt.layout(Size {
            width,
            height: 100.0,
        });
    }
    rt.bounds_snapshot_for_test()
        .into_iter()
        .find_map(|(id, rect)| {
            (rt.arena().get(id).unwrap().type_name() == "AutoChromeProbe").then_some(rect)
        })
        .unwrap()
}
#[test]
fn auto_chrome_measure_shrinks_keeps_real_body_floor_and_retires_idle_work() {
    openapp_test_worker::on_main(|| {
        let (mut warm, preferred, calls, body_width) = fixture(180.0);
        let wide = settle(&mut warm, 320.0);
        assert_eq!(
            wide.size,
            Size {
                width: 180.0,
                height: 20.0
            }
        );
        assert!(calls.get() > 0, "own chrome was really measured");
        let narrow = settle(&mut warm, 120.0);
        let (mut cold, _, _, _) = fixture(180.0);
        assert_eq!(narrow, settle(&mut cold, 120.0));
        assert_eq!(narrow.size.width, 120.0);
        assert_eq!(settle(&mut warm, 320.0), wide);
        preferred.set(40.0);
        assert_eq!(
            settle(&mut warm, 320.0).size.width,
            80.0,
            "real body owns its floor"
        );
        body_width.set(100.0);
        assert_eq!(
            settle(&mut warm, 320.0).size.width,
            100.0,
            "fresh intrinsic declaration replaces the first stash"
        );
        body_width.set(80.0);
        assert_eq!(
            settle(&mut warm, 320.0).size.width,
            80.0,
            "intrinsic shrink must not ratchet the floor"
        );
        preferred.set(260.0);
        assert_eq!(
            settle(&mut warm, 320.0).size.width,
            260.0,
            "tracked chrome change remeasures"
        );
        let measured = calls.get();
        let solves = warm.root_solve_work_for_test();
        let same = settle(&mut warm, 320.0);
        assert_eq!(same.size.width, 260.0);
        assert_eq!(
            calls.get(),
            measured,
            "idle must not restamp/recompute the proxy"
        );
        assert_eq!(
            warm.root_solve_work_for_test(),
            solves,
            "idle causes zero root solves"
        );
    });
}
