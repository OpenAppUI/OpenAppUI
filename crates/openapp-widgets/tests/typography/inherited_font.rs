use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{GeometryCtx, PaintCtx, Renderable, Runtime, StyleProps, Styled, Widget};
use openapp_widgets::{column, container};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

type Records = Rc<RefCell<Vec<(&'static str, &'static str, f32)>>>;
struct Probe {
    name: &'static str,
    records: Records,
    props: StyleProps,
}
impl Renderable for Probe {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.records
            .borrow_mut()
            .push((self.name, "paint", ctx.theme.font_size));
    }
}
impl Widget for Probe {
    fn type_name(&self) -> &'static str {
        self.name
    }
    fn style_properties(&self) -> Option<&StyleProps> {
        Some(&self.props)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let theme = ctx.theme();
        self.records
            .borrow_mut()
            .push((self.name, "measure", theme.font_size));
        let size = theme.font_size;
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let size = {
                Size {
                    width: size * 3.0,
                    height: size,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        ctx: &GeometryCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.records
            .borrow_mut()
            .push((self.name, "geometry", ctx.theme.font_size));
    }
}

#[test]
fn reactive_parent_font_reaches_measure_geometry_and_paint_without_overriding_child() {
    on_main(|| {
        let font = Signal::new(18.0);
        let records: Records = Rc::default();
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            container().font_size(font.clone()).body(
                column()
                    .child(Probe {
                        name: "inherited",
                        records: records.clone(),
                        props: StyleProps::default(),
                    })
                    .child(Probe {
                        name: "explicit",
                        records: records.clone(),
                        props: StyleProps::default()
                            .with_font_size(openapp_style::FontSize::Px(12.0)),
                    }),
            )
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(id);
        rt.layout(Size {
            width: 600.0,
            height: 300.0,
        });
        rt.paint(&mut MockPainter::default());
        for phase in ["measure", "geometry", "paint"] {
            assert!(
                records.borrow().contains(&("inherited", phase, 18.0)),
                "missing inherited 18px {phase}: {:?}",
                records.borrow()
            );
            assert!(
                records.borrow().contains(&("explicit", phase, 12.0)),
                "missing explicit 12px {phase}"
            );
        }
        records.borrow_mut().clear();
        font.set(27.0);
        SignalRuntime::flush();
        rt.drain_pending_signal_dirty();
        assert!(rt.needs_redraw());
        rt.tick(
            &[],
            Size {
                width: 600.0,
                height: 300.0,
            },
            &mut MockPainter::default(),
        );
        for phase in ["measure", "geometry", "paint"] {
            assert!(
                records.borrow().contains(&("inherited", phase, 27.0)),
                "missing live 27px {phase}: {:?}",
                records.borrow()
            );
        }
        assert!(!records
            .borrow()
            .iter()
            .any(|(name, _, value)| *name == "explicit" && *value != 12.0));
        for (id, rect) in rt.bounds_snapshot_for_test() {
            match rt.arena().get(id).unwrap().type_name() {
                "inherited" => assert_eq!(rect.size.height, 27.0, "natural height must remeasure"),
                "explicit" => assert_eq!(rect.size.height, 12.0),
                _ => (),
            }
        }
    });
}

#[test]
fn theme_scope_resets_ancestor_font_property() {
    on_main(|| {
        use openapp_style::{ThemeSpec, TypeScale};
        let font = Signal::new(40.0);
        let records: Records = Rc::default();
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            container()
                .font_size(font.clone())
                .body(openapp_widgets::with_theme(
                    ThemeSpec::light().with_type_scale(TypeScale::baseline().with_body(30.0)),
                    Probe {
                        name: "scoped",
                        records: records.clone(),
                        props: StyleProps::default(),
                    },
                ))
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(id);
        rt.tick(
            &[],
            Size {
                width: 600.0,
                height: 300.0,
            },
            &mut MockPainter::default(),
        );
        for phase in ["measure", "geometry", "paint"] {
            assert!(records.borrow().contains(&("scoped", phase, 30.0)));
        }
        records.borrow_mut().clear();
        font.set(50.0);
        SignalRuntime::flush();
        rt.tick(
            &[],
            Size {
                width: 600.0,
                height: 300.0,
            },
            &mut MockPainter::default(),
        );
        assert!(!records.borrow().iter().any(|(_, _, value)| *value != 30.0));
    });
}

#[test]
fn mounted_font_cascade_restores_sibling_inheritance() {
    on_main(|| {
        use openapp_paint::Paragraph;
        let mut harness = openapp_widgets_testkit::mount(
            Size {
                width: 400.0,
                height: 200.0,
            },
            || {
                column()
                    .font_size(18.0)
                    .child(
                        container()
                            .font_size(12.0)
                            .body(openapp_widgets::text("First")),
                    )
                    .child(openapp_widgets::text("Second"))
            },
        );
        let mut painter = MockPainter::new();
        openapp_widgets_testkit::paint_frame_into(&mut harness, &mut painter);
        for ((text, size), actual) in [("First", 12.0), ("Second", 18.0)]
            .into_iter()
            .zip(&painter.paragraph_records)
        {
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                text,
                size,
                openapp_paint::Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(actual.intrinsic_size, expected.intrinsic_size());
        }
        assert_eq!(painter.paragraph_records.len(), 2);
    });
}

#[test]
fn live_theme_font_changes_remeasure_but_color_changes_do_not() {
    on_main(|| {
        use openapp_style::Theme;
        let records: Records = Rc::default();
        let mut rt = Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            column().child(Probe {
                name: "theme",
                records: records.clone(),
                props: StyleProps::default(),
            })
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(id);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        for size in [18.0, 28.0] {
            records.borrow_mut().clear();
            let mut next = Theme::light();
            next.type_scale.body = size;
            theme.set(next);
            SignalRuntime::flush();
            rt.tick(
                &[],
                Size {
                    width: 600.0,
                    height: 300.0,
                },
                &mut MockPainter::default(),
            );
            for phase in ["measure", "geometry", "paint"] {
                assert!(
                    records.borrow().contains(&("theme", phase, size)),
                    "theme size must reach {phase}: {:?}",
                    records.borrow()
                );
            }
        }
        records.borrow_mut().clear();
        let mut next = theme.peek();
        next.primary = openapp_paint::Color::rgb(10, 100, 170);
        theme.set(next);
        SignalRuntime::flush();
        rt.tick(
            &[],
            Size {
                width: 600.0,
                height: 300.0,
            },
            &mut MockPainter::default(),
        );
        assert!(
            !records
                .borrow()
                .iter()
                .any(|(_, phase, _)| *phase == "measure"),
            "color-only theme changes must keep measure caches"
        );
    });
}
