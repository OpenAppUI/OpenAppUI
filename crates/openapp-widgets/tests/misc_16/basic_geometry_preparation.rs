//! Representative controls must consume prepared geometry before their first
//! paint, after resizing, and after state changes. Assertions observe bound
//! application state, not private caches or copied hit-test implementations.

use crate::common::{on_main, test_box};
use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{CalendarDate, CalendarView, Dial, Slider, TabPanel};

fn mount<T: 'static>(
    size: Size,
    build: impl FnOnce() -> (Box<dyn Widget>, Signal<T>),
) -> (Runtime, Signal<T>) {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let (widget, value) = runtime.scope_run(build);
    let (root, _) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(root);
    runtime.layout(size);
    (runtime, value)
}

#[test]
fn slider_midpoint_before_paint_and_after_resize() {
    on_main(|| {
        let (mut runtime, value) = mount(
            Size {
                width: 200.0,
                height: 40.0,
            },
            || {
                let value = Signal::new(0.0);
                (
                    Box::new(
                        Slider::new(value.clone())
                            .range(0.0, 100.0)
                            .show_value(false),
                    ),
                    value,
                )
            },
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 100.0;
            let __w606_input_2 = 20.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert!(
            (value.peek() - 50.0).abs() < 0.001,
            "center of symmetric track is domain midpoint before paint"
        );
        runtime.paint(&mut MockPainter::new());
        value.set(0.0);
        runtime.layout(Size {
            width: 400.0,
            height: 40.0,
        });
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 200.0;
            let __w606_input_2 = 20.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert!(
            (value.peek() - 50.0).abs() < 0.001,
            "resize must change interaction extent without repaint"
        );
    });
}

#[test]
fn dial_top_is_midpoint_before_paint_and_after_resize() {
    on_main(|| {
        let (mut runtime, value) = mount(
            Size {
                width: 200.0,
                height: 200.0,
            },
            || {
                let value = Signal::new(0.0);
                (Box::new(Dial::new(value.clone()).range(0.0, 100.0)), value)
            },
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 100.0;
            let __w606_input_2 = 80.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert!(
            (value.peek() - 50.0).abs() < 0.001,
            "top of dial's symmetric sweep is midpoint"
        );
        runtime.paint(&mut MockPainter::new());
        value.set(0.0);
        runtime.layout(Size {
            width: 400.0,
            height: 200.0,
        });
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 200.0;
            let __w606_input_2 = 80.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert!((value.peek() - 50.0).abs() < 0.001);
    });
}

#[test]
fn tab_headers_select_before_paint_and_remain_stable_after_paint() {
    on_main(|| {
        let (mut runtime, value) = mount(
            Size {
                width: 240.0,
                height: 160.0,
            },
            || {
                let value = Signal::new(0u8);
                // Empty labels isolate the two 32px padding-only header bands.
                let tabs = TabPanel::new(value.clone())
                    .tab(0, "", test_box(10.0, 10.0))
                    .tab(1, "", test_box(10.0, 10.0));
                (Box::new(tabs), value)
            },
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 48.0;
            let __w606_input_2 = 16.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(value.peek(), 1);
        runtime.paint(&mut MockPainter::new());
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 16.0;
            let __w606_input_2 = 16.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(value.peek(), 0);
    });
}

#[test]
fn calendar_day_and_month_navigation_are_ready_before_paint() {
    on_main(|| {
        let (mut runtime, value) = mount(
            // w3-34b: the calendar's grid height (280) is its minimum — a
            // 240-px window would overflow it.
            Size {
                width: 350.0,
                height: 280.0,
            },
            || {
                let value = Signal::new(CalendarDate {
                    year: 2026,
                    month: 9,
                    day: 1,
                });
                (Box::new(CalendarView::new(value.clone())), value)
            },
        );
        // September 2026 begins on Tuesday. The 7-column, 8-row calendar
        // places Sept15 at column2, day-grid row2 (125,157.5) — 35-px rows in
        // the 280-px grid (w3-34b; was (125,135) for 30-px rows at 240).
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 125.0;
            let __w606_input_2 = 157.5;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        assert_eq!(
            value.peek(),
            CalendarDate {
                year: 2026,
                month: 9,
                day: 15
            }
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 325.0;
            let __w606_input_2 = 15.0;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }; // next-month header button
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 225.0;
            let __w606_input_2 = 157.5;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }; // October15 is Thursday (w3-34b; was y 135)
        assert_eq!(
            value.peek(),
            CalendarDate {
                year: 2026,
                month: 10,
                day: 15
            }
        );
        runtime.paint(&mut MockPainter::new());
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = 275.0;
            let __w606_input_2 = 157.5;
            let runtime: &mut Runtime = __w606_input_0;
            let x: f32 = __w606_input_1;
            let y: f32 = __w606_input_2;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        }; // October16 (w3-34b; was y 135)
        assert_eq!(
            value.peek(),
            CalendarDate {
                year: 2026,
                month: 10,
                day: 16
            }
        );
    });
}

/// Transient layout and preparation must finish before the paint-only phase.
/// This probe records stage entry, without inspecting production source text.
struct DetachedSplitProbe {
    split: openapp_widgets::Splitter,
    prepares: std::rc::Rc<std::cell::Cell<usize>>,
    /// Size-door calls (heat 3 / U5-1: was `Renderable::layout` calls).
    measures: std::rc::Rc<std::cell::Cell<usize>>,
}

impl openapp_widget::Renderable for DetachedSplitProbe {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.split.paint(ctx, bounds);
    }
}

impl Widget for DetachedSplitProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.split.layout_style()
    }
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.measures.set(self.measures.get() + 1);
        self.split.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.measures.set(self.measures.get() + 1);
        self.split.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.split.taffy_style_contribution()
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.prepares.set(self.prepares.get() + 1);
        self.split.prepare_geometry(ctx, bounds);
    }
}

#[test]
fn splitter_own_geometry_prepares_without_signals_and_paints_without_layout() {
    use openapp_paint::test_support::mock::PaintCall;
    use openapp_paint::{Color, Paint};
    use openapp_widget::Sizable;
    on_main(|| {
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
            let prepares = std::rc::Rc::new(std::cell::Cell::new(0));
            let measures = std::rc::Rc::new(std::cell::Cell::new(0));
            let ink = Color::rgba(7, 51, 103, 255);
            let root = openapp_widget::build_arena::paint_build(|| {
                let split = openapp_widgets::Splitter::new(vec![test_box(1.0, 1.0), test_box(1.0, 1.0)])
                    .divider_style(openapp_widget::HairlineStyle::new().thickness(4.0).color(ink))
                    .width(openapp_style::Dimension::Px(200.0)).height(openapp_style::Dimension::Px(80.0));
                DetachedSplitProbe { split, prepares: prepares.clone(), measures: measures.clone() }
            });
            let bounds = openapp_geo::space::Rect::new(10.0, 20.0, 200.0, 80.0);
            // Explicit paint authority exists before the no-allocation interval.
            // It is retained across both paints and never bound into the inline
            // template: preparation remains the transient, signal-free path.
            let allocation = Signal::new(Some(bounds));
            let direction = Signal::new(openapp_geo::LayoutDirection::Ltr);
            let owner = openapp_widget::DetachedPaintFixture::new(
                openapp_widget::GeometryBinding::detached(allocation.read_only(), direction.read_only()));
            let signals_before = openapp_signals::SignalRuntime::signal_count();
            let derived_before = openapp_signals::SignalRuntime::derived_count();
            crate::common::refresh_widget_geometry(&root, bounds);
            assert!(prepares.get() > 0, "explicit Splitter own geometry was prepared");
            assert_eq!(openapp_signals::SignalRuntime::signal_count(), signals_before);
            assert_eq!(openapp_signals::SignalRuntime::derived_count(), derived_before);
            let prepared_calls = prepares.get();
            let measure_calls = measures.get();
            let arena = openapp_widget::WidgetArena::new();
            // Fixture id: detached paint fixture; not resolved in arena.
            let id = openapp_geo::WidgetId::from_raw(std::num::NonZeroU64::new(1).unwrap());
            for _ in 0..2 {
                let mut painter = MockPainter::new();
                let mut ctx = openapp_widgets_testkit::themed_paint_ctx(&mut painter, &openapp_style::Theme::light(), 1.0, id, &arena);
                owner.paint(&mut ctx, &root);
                drop(ctx);
                assert!(painter.calls.iter().any(|call| matches!(call, PaintCall::FillRect { rect, paint: Paint::Solid(color) } if *color == ink && *rect == openapp_geo::space::Rect::new(108.0, 20.0, 4.0, 80.0))), "the prepared equal-pane divider must paint at its known position");
            }
            assert_eq!(prepares.get(), prepared_calls, "paint must not invoke preparation");
            assert_eq!(measures.get(), measure_calls, "paint must not invoke a size door");
            assert_eq!(openapp_signals::SignalRuntime::signal_count(), signals_before);
            assert_eq!(openapp_signals::SignalRuntime::derived_count(), derived_before);
        });
    });
}

#[test]
fn mounted_root_before_first_layout_remains_unprepared_then_publishes_on_real_layout() {
    on_main(|| {
        struct Probe {
            bounds: openapp_widget::GeometryBounds,
            prepares: std::rc::Rc<std::cell::Cell<usize>>,
        }
        impl openapp_widget::Renderable for Probe {
            fn paint(
                &self,
                _: &mut openapp_widget::PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Probe {
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(
                    Size {
                        width: 80.0,
                        height: 20.0,
                    }
                    .into(),
                )
            }
            fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
                Some(
                    openapp_widget::GeometryMount::bounds(&self.bounds)
                        .and(openapp_widget::GeometryMount::prepare()),
                )
            }
            fn prepare_geometry(
                &self,
                _: &openapp_widget::GeometryCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
                self.prepares.set(self.prepares.get() + 1);
            }
        }
        let prepares = std::rc::Rc::new(std::cell::Cell::new(0));
        let geometry = openapp_widget::GeometryBounds::default();
        let mut runtime = Runtime::new(openapp_platform::WindowId::from_raw(
            std::num::NonZeroU64::new(601_777).unwrap(),
        ));
        let (root, _) = runtime.arena_mut().insert(Box::new(Probe {
            bounds: geometry.clone(),
            prepares: prepares.clone(),
        }));
        runtime.set_root(root);
        runtime.prepare_geometry();
        assert_eq!(
            prepares.get(),
            0,
            "no geometry may be fabricated before native layout"
        );
        assert!(geometry.get().is_none());
        assert!(
            geometry.is_bound(),
            "canonical binding discovery still runs before first layout"
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::Point::new(1.0, 1.0),
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            prepares.get(),
            0,
            "pre-frame input must retain the unready state"
        );
        runtime.layout(Size {
            width: 200.0,
            height: 120.0,
        });
        assert!(
            geometry.get().is_some(),
            "the first actual layout publishes its canonical owner"
        );
        assert!(
            prepares.get() > 0,
            "the unready return must not mark the revision gate clean"
        );
        let before = prepares.get();
        runtime.prepare_geometry();
        assert_eq!(
            prepares.get(),
            before,
            "unchanged prepared geometry still uses the ordinary clean gate"
        );
    });
}
