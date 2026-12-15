//! Horizontal insertion chrome follows committed geometry under a still pointer.
use openapp_geo::{space, Size};
use openapp_platform::Key;
use openapp_signals::Signal;
use openapp_widget::{
    DragGhost, DragSourceDecl, DropDecl, DropPlacement, GeometryBounds, GeometryMount, MountCtx,
    PaintCtx, Renderable, Sizable, StyleProps, Widget, WidgetApp,
};
use openapp_widgets::{column, row, scroll_area, ScrollController};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};
struct Tile {
    id: usize,
    source: bool,
    bounds: GeometryBounds,
    entered: Signal<usize>,
    drops: Rc<RefCell<Vec<usize>>>,
    right: bool,
}
impl Renderable for Tile {
    fn paint(&self, ctx: &mut PaintCtx<'_>, r: space::Rect<space::Committed>) {
        ctx.painter.fill_rect(
            r,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(240, 240, 240)),
        );
    }
}
impl Widget for Tile {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |_input| {
            openapp_widget::Measured::new(openapp_geo::Size {
                width: _input.width.unwrap_or(80.0),
                height: _input.height.unwrap_or(40.0),
            })
            .with_first_baseline(None)
        }))
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        None
    }
    fn geometry(&self) -> Option<GeometryMount> {
        Some(GeometryMount::bounds(&self.bounds))
    }
    fn mount(&self, m: &MountCtx<'_>) {
        if self.source {
            m.drag_source(DragSourceDecl::new(|_| 0usize).ghost(|_| DragGhost::Own));
            return;
        }
        let id = self.id;
        let entered = self.entered.clone();
        let drops = self.drops.clone();
        let bounds = self.bounds.clone();
        let right = self.right;
        m.drop_target(
            DropDecl::new(move |_: usize, _| drops.borrow_mut().push(id))
                .resolve(move |_: &usize, _| {
                    let r = bounds.local_peek()?;
                    Some(if right {
                        DropPlacement::Right(r)
                    } else {
                        DropPlacement::Left(r)
                    })
                })
                .enter_probe_for_test(move |_| entered.set(id)),
        );
    }
}
#[test]
fn stationary_drag_retargets_after_scroll_and_horizontal_marker_clears_on_escape() {
    on_main(|| {
        for (right, rtl) in [(false, false), (true, false), (false, true), (true, true)] {
            let entered = Signal::new(usize::MAX);
            let drops = Rc::new(RefCell::new(Vec::new()));
            let scroll = ScrollController::new();
            let e = entered.clone();
            let d = drops.clone();
            let sc = scroll.clone();
            let app = WidgetApp::new(move || {
                let tile = |id, source| Tile {
                    id,
                    source,
                    bounds: GeometryBounds::default(),
                    entered: e.clone(),
                    drops: d.clone(),
                    right,
                };
                WidgetApp::root(
                    column().child(tile(0, true)).child(
                        scroll_area(
                            row()
                                .child(tile(1, false))
                                .child(tile(2, false))
                                .child(tile(3, false)),
                        )
                        .with_controller(sc.clone())
                        .horizontal(true)
                        .width(160.)
                        .height(40.),
                    ),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 160.,
                height: 80.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            if rtl {
                h.app_mut().set_layout_direction(
                    openapp_platform::WindowId::MAIN,
                    openapp_geo::LayoutDirection::Rtl,
                );
                h.tick_until_idle();
            }
            let start = openapp_geo::Point::new(40., 20.);
            let pointer = openapp_geo::Point::new(if rtl { 120. } else { 40. }, 60.);
            let x = if right { 79. } else { 0. } + if rtl { 80. } else { 0. };
            let before = h.pixel_at_logical(x, 45.);
            h.mouse_down(start);
            h.mouse_move(pointer);
            h.tick_until_idle();
            assert_eq!(entered.peek(), 1);
            assert_ne!(
                h.pixel_at_logical(x, 45.),
                before,
                "horizontal marker paints"
            );
            scroll.scroll_to(space::Point::<space::Content>::new(80., 0.));
            h.tick_until_idle();
            assert_eq!(
                entered.peek(),
                2,
                "committed geometry must retarget hover without another pointer event"
            );
            h.mouse_up(pointer);
            h.tick_until_idle();
            assert_eq!(*drops.borrow(), vec![2]);
            let stopped = h.pixel_at_logical(x, 45.);
            assert_eq!(stopped, before, "drop clears insertion marker");
            h.mouse_down(start);
            h.mouse_move(pointer);
            h.tick_until_idle();
            h.press_key(Key::Escape);
            h.mouse_up(pointer);
            h.tick_until_idle();
            assert_eq!(*drops.borrow(), vec![2], "cancel never drops");
            assert_eq!(h.pixel_at_logical(x, 45.), before);
        }
    });
}
