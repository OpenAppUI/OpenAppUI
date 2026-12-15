//! #3 acceptance witnesses: mounted Splitter interaction must be ready after
//! layout, independent of paint. These tests assert the prepared-geometry
//! contract. Passing controls use identical
//! coordinates and gestures after painting to establish fixture validity.

use std::{cell::RefCell, num::NonZeroU64, rc::Rc};

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{CursorIcon, Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widget::Widget;
use openapp_widgets::{Orientation, Splitter};

use crate::common::{on_main, test_box};

const INITIAL: Size = Size {
    width: 800.0,
    height: 200.0,
};
const RESIZED: Size = Size {
    width: 1000.0,
    height: 200.0,
};

struct Fixture {
    runtime: Runtime,
    root: WidgetId,
    weights: Signal<Vec<f32>>,
    native_calls: Rc<RefCell<Vec<CursorIcon>>>,
}

impl Fixture {
    fn laid_out() -> Self {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x3301).unwrap()));
        let (splitter, weights) = runtime.scope_run(|| {
            let weights = Signal::new(vec![1.0, 1.0]);
            let splitter = Splitter::new(vec![test_box(20.0, 20.0), test_box(20.0, 20.0)])
                .orientation(Orientation::Horizontal)
                .sizes(weights.clone());
            (splitter, weights)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(splitter));
        runtime.set_root(root);
        let native_calls = Rc::new(RefCell::new(Vec::new()));
        let calls = native_calls.clone();
        runtime.bind_window_sink(std::rc::Rc::new(
            openapp_widgets_testkit::RecordingWindowSink::with_observer({
                let callback: std::rc::Rc<dyn Fn(openapp_geo::CursorIcon)> =
                    Rc::new(move |icon| calls.borrow_mut().push(icon));
                std::rc::Rc::new(move |event| match event {
                    openapp_widgets_testkit::WindowSinkEvent::CursorIcon(value) => {
                        callback(value);
                        true
                    }
                    _ => true,
                })
            }),
        ));
        runtime.layout(INITIAL);
        let fixture = Self {
            runtime,
            root,
            weights,
            native_calls,
        };
        fixture.assert_panes(&[(0.0, 400.0), (400.0, 400.0)]);
        fixture
    }

    fn paint(&mut self) {
        self.runtime.paint(&mut MockPainter::new());
    }

    fn move_to(&mut self, x: f32) -> CursorIcon {
        self.runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(x, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        self.runtime.last_resolved_cursor()
    }

    fn assert_resize_cursor(&mut self, x: f32) {
        assert_eq!(
            self.move_to(x),
            CursorIcon::EwResize,
            "current seam at x={x}"
        );
        assert_eq!(
            self.native_calls.borrow().last(),
            Some(&CursorIcon::EwResize),
            "the resolved seam cursor must reach the native sink"
        );
    }

    fn drag(&mut self, from: f32, to: f32) {
        self.move_to(from);
        self.runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(from, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        self.move_to(to);
        self.runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(to, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    }

    fn assert_weights(&self, expected: &[f32]) {
        let actual = self.weights.peek();
        assert_eq!(actual.len(), expected.len());
        for (index, (&got, &want)) in actual.iter().zip(expected).enumerate() {
            assert!(
                (got - want).abs() < 0.0001,
                "drag must update pane {index} weight: expected {expected:?}, got {actual:?}"
            );
        }
    }

    fn assert_panes(&self, expected: &[(f32, f32)]) {
        let mut children = Vec::new();
        self.runtime
            .arena()
            .get(self.root)
            .unwrap()
            .children(&mut children);
        assert_eq!(children.len(), expected.len());
        for (id, &(x, width)) in children.into_iter().zip(expected) {
            let rect = self.runtime.bounds_for_test_support().get(id).unwrap();
            assert!(
                (rect.origin.x - x).abs() < 0.01 && (rect.size.width - width).abs() < 0.01,
                "expected pane x={x}, width={width}, got {rect:?}"
            );
        }
    }
}

#[test]
fn control_painted_seam_and_interiors_reach_native_cursor_sink() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        fixture.paint();
        fixture.assert_resize_cursor(400.0);
        assert_eq!(fixture.move_to(200.0), CursorIcon::Default);
        assert_eq!(fixture.move_to(600.0), CursorIcon::Default);
        assert_eq!(
            fixture.native_calls.borrow().as_slice(),
            &[CursorIcon::EwResize, CursorIcon::Default],
            "OS calls are deduplicated"
        );
    });
}

#[test]
fn control_painted_drag_updates_weights_and_committed_panes() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        fixture.paint();
        fixture.drag(400.0, 480.0);
        fixture.assert_weights(&[1.2, 0.8]);
        fixture.runtime.layout(INITIAL);
        fixture.assert_panes(&[(0.0, 480.0), (480.0, 320.0)]);
    });
}

#[test]
fn control_size_signal_change_uses_current_weights_without_repaint() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        fixture.paint();
        fixture.weights.set(vec![1.0, 3.0]);
        fixture.runtime.layout(INITIAL);
        fixture.assert_panes(&[(0.0, 200.0), (200.0, 600.0)]);
        fixture.assert_resize_cursor(200.0);
        assert_eq!(fixture.move_to(400.0), CursorIcon::Default);
        fixture.drag(200.0, 280.0);
        fixture.assert_weights(&[1.4, 2.6]);
        fixture.runtime.layout(INITIAL);
        fixture.assert_panes(&[(0.0, 280.0), (280.0, 520.0)]);
    });
}

#[test]
fn layout_without_paint_has_a_live_seam_cursor() {
    on_main(|| Fixture::laid_out().assert_resize_cursor(400.0));
}

#[test]
fn layout_without_paint_allows_divider_drag() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        fixture.drag(400.0, 480.0);
        fixture.assert_weights(&[1.2, 0.8]);
        fixture.runtime.layout(INITIAL);
        fixture.assert_panes(&[(0.0, 480.0), (480.0, 320.0)]);
    });
}

#[test]
fn resize_without_repaint_moves_cursor_and_drag_seam() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        fixture.paint();
        fixture.runtime.layout(RESIZED);
        fixture.assert_panes(&[(0.0, 500.0), (500.0, 500.0)]);
        fixture.assert_resize_cursor(500.0);
        assert_eq!(
            fixture.move_to(400.0),
            CursorIcon::Default,
            "old seam is now pane interior"
        );
        fixture.drag(500.0, 600.0);
        fixture.assert_weights(&[1.2, 0.8]);
        fixture.runtime.layout(RESIZED);
        fixture.assert_panes(&[(0.0, 600.0), (600.0, 400.0)]);
    });
}

#[test]
fn painting_does_not_publish_interaction_geometry() {
    on_main(|| {
        let mut fixture = Fixture::laid_out();
        let before = fixture.move_to(400.0);
        fixture.paint();
        let after = fixture.move_to(400.0);
        assert_eq!(
            before, after,
            "paint changed the cursor at unchanged layout/state/pointer"
        );
        assert_eq!(after, CursorIcon::EwResize, "independent known seam oracle");
    });
}

#[test]
fn split_view_before_paint_cursor_drag_and_resize() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x3302).unwrap()));
        let (split, fraction) = runtime.scope_run(|| {
            let fraction = Signal::new(vec![0.5, 1.0 - (0.5)]);
            let split = openapp_widgets::Splitter::new_boxed(vec![
                (test_box(20.0, 20.0)).into_boxed_widget(),
                (test_box(20.0, 20.0)).into_boxed_widget(),
            ])
            .sizes(fraction.clone());
            (split, fraction)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(split));
        runtime.set_root(root);
        runtime.layout(INITIAL);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(400.0, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(400.0, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(480.0, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(480.0, 100.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!((fraction.peek()[0] - 0.6).abs() < 0.0001);
        runtime.layout(RESIZED);
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(600.0, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
        runtime.paint(&mut MockPainter::new());
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(600.0, 100.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
    });
}

#[test]
fn sidebar_both_edges_share_cursor_and_drag_geometry_before_paint() {
    use openapp_widget::Sizable;
    use openapp_widgets::{Sidebar, SidebarPosition};
    on_main(|| {
        for (position, expected_width) in [
            (SidebarPosition::Leading, 280.0),
            (SidebarPosition::Trailing, 120.0),
        ] {
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x3303).unwrap()));
            let (sidebar, width) = runtime.scope_run(|| {
                let width = Signal::new(200.0);
                let sidebar = Sidebar::new(test_box(20.0, 20.0))
                    .position(position)
                    .resizable(true)
                    .resizable_width_range(0.0..=f32::INFINITY)
                    .resizable_width(width.clone())
                    .width(openapp_style::Dimension::Px(400.0));
                (sidebar, width)
            });
            let (root, _) = runtime.insert_dyn_scoped(Box::new(sidebar));
            runtime.set_root(root);
            runtime.layout(Size {
                width: 400.0,
                height: 200.0,
            });
            let point = |x| Point::new(x, 100.0);
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point(200.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert_eq!(runtime.last_resolved_cursor(), CursorIcon::EwResize);
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: point(200.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: point(280.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: point(280.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert!(
                (width.peek() - expected_width).abs() < 0.01,
                "resize direction follows attachment edge"
            );
        }
    });
}
