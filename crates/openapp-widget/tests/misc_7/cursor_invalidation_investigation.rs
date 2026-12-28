//! Regression for stationary cursor invalidation, resize and removal.
//! These assertions document the current bug; invert stale expectations when fixing it.
use openapp_geo::{Point, Size};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_test_worker::on_main;

struct CursorLeaf {
    props: openapp_widget::StyleProps,
}
impl Renderable for CursorLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CursorLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.,
            height: 100.,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        Some(&self.props)
    }
}
#[test]
fn stationary_cursor_updates_after_mutation_resize_and_removal() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(991).unwrap()));
            let cursor = Signal::new(CursorIcon::Wait);
            let (id, _handle) = runtime.arena_mut().insert_dyn(Box::new(CursorLeaf {
                props: openapp_widget::StyleProps::default().with_cursor(cursor.clone()),
            }));
            runtime.set_root(id);
            let calls = Rc::new(RefCell::new(Vec::new()));
            let output = calls.clone();
            runtime.bind_window_sink(std::rc::Rc::new(
                openapp_widget::test_support::RecordingWindowSink::with_observer({
                    let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                        Rc::new(move |icon| output.borrow_mut().push(icon));
                    std::rc::Rc::new(move |event| match event {
                        openapp_widget::test_support::WindowSinkEvent::CursorIcon(value) => {
                            callback(value);
                            true
                        }
                        _ => true,
                    })
                }),
            ));
            let viewport = Size {
                width: 100.,
                height: 100.,
            };
            let mut painter = MockPainter::new();
            runtime.tick(&[], viewport, &mut painter);
            let movement = openapp_platform::input_recipe::MouseMove {
                pos: Point::new(50., 50.),
                modifiers: Modifiers::NONE,
            }
            .build();
            runtime.dispatch_event(&movement);
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Wait);
            cursor.set(CursorIcon::Pointer);
            runtime.tick(&[], viewport, &mut painter);
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "full tick refreshes reactive cursor"
            );
            runtime.dispatch_event(&UiEvent::FocusLost);
            runtime.dispatch_event(&UiEvent::FocusGained);
            runtime.tick(&[], viewport, &mut painter);
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Pointer,
                "focus cycle preserves fresh cursor"
            );
            runtime.dispatch_event(&movement);
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Pointer);
            runtime.dispatch_event(&movement);
            assert_eq!(
                &*calls.borrow(),
                &[CursorIcon::Wait, CursorIcon::Pointer],
                "same icon is deduped"
            );
            runtime.tick(
                &[],
                Size {
                    width: 20.,
                    height: 20.,
                },
                &mut painter,
            );
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Default,
                "pointer now outside resized root"
            );
            runtime.dispatch_event(&movement);
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Default);
            runtime.tick(&[], viewport, &mut painter);
            runtime.dispatch_event(&movement);
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Pointer);
            runtime.remove_widget(id);
            runtime.tick(&[], viewport, &mut painter);
            assert_eq!(
                runtime.last_resolved_cursor(),
                CursorIcon::Default,
                "removed cursor owner is retired"
            );
            runtime.dispatch_event(&UiEvent::MouseLeave);
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::Default);
        });
    });
}
