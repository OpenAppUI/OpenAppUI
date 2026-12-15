//! Independent raster witness: identical first-line glyphs share their ink row.
use openapp_geo::{Rect, Size};
use openapp_platform::query::Query;
use openapp_text::{EditHistory, GapBuffer};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{form, text_area};
use openapp_widgets_testkit::{on_main, MountSpec};
#[test]
fn form_label_and_tall_text_area_share_the_first_ink_baseline() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                form().width(420.0).row(
                    "mmmm",
                    text_area(EditHistory::new(GapBuffer::from("mmmm\nmmmm")))
                        .build()
                        .height(120.0),
                ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 440.0,
            height: 180.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let label = h
            .find(Query::label("mmmm"))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Paragraph)
            .expect("label ink owner")
            .bounds
            .unwrap();
        let field_id = h.find(Query::type_name("TextArea"))[0].owner;
        let field = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .bounds_for_test_support()
            .get(field_id)
            .unwrap();
        let frame = h.snapshot();
        // Exclude the field's border, scrollbar and caret. Identical glyphs in
        // the same body font have the same distance from ink bottom to baseline.
        let label_row = first_band(&frame, label);
        let field_row = first_band(
            &frame,
            Rect::new(
                field.origin.x + 8.0,
                field.origin.y + 4.0,
                70.0,
                field.size.height - 8.0,
            ),
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch9/w5-194/frames/text-area");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &root, None).unwrap();
        assert!((label_row-field_row).abs()<=1.0,"first text baselines must align: label ink row {label_row}, tall control first ink row {field_row}");
    });
}

#[test]
fn an_explicit_taller_field_moves_its_centered_baseline_and_unknown_height_is_top_aligned() {
    on_main(|| {
        use openapp_widgets::{text_field, VerticalAlign};
        let centered = text_field(EditHistory::new(GapBuffer::from("mmmm")))
            .vertical_align(VerticalAlign::Center)
            .build();
        let top = text_field(EditHistory::new(GapBuffer::from("mmmm")))
            .vertical_align(VerticalAlign::Top)
            .build();
        let theme = openapp_style::ComputedStyle::root_default();
        let measure = centered
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap();
        let natural = measure(openapp_widget::MeasureInput::default());
        let top_natural = top
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::default());
        assert_eq!(
            natural.first_baseline, top_natural.first_baseline,
            "without extra height there is no centering slack"
        );
        let tall = measure(openapp_widget::MeasureInput::new(
            Some(180.0),
            Some(natural.size.height + 40.0),
        ));
        // `Measured.size` is the natural size; the solve applies the known
        // height itself, and the baseline follows it.
        assert_eq!(
            tall.size.height, natural.size.height,
            "Measured.size stays the natural size"
        );
        let shift = tall.first_baseline.unwrap() - natural.first_baseline.unwrap();
        assert!(
            (shift - 20.0).abs() < 0.01,
            "a centered line follows half the explicit height increase, got {shift}"
        );
    });
}

struct BaselineLeaf {
    name: &'static str,
    size: Size,
    baseline: openapp_widget::MaybeSignal<Option<f32>>,
    sizing: openapp_widget::LayoutStyle,
}
impl openapp_widget::Sizable for BaselineLeaf {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}
impl openapp_widget::Renderable for BaselineLeaf {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for BaselineLeaf {
    fn type_name(&self) -> &'static str {
        self.name
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        self.into_layout_style()
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let size = self.size;
        let baseline = self.baseline.get();
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
            .with_first_baseline(baseline)
        }))
    }
}
fn leaf(name: &'static str, height: f32, baseline: Option<f32>) -> BaselineLeaf {
    BaselineLeaf {
        name,
        size: Size {
            width: 40.0,
            height,
        },
        baseline: baseline.into(),
        sizing: Default::default(),
    }
}
#[test]
fn a_nested_container_propagates_its_first_leafs_baseline_and_nontext_uses_its_bottom() {
    on_main(|| {
        use openapp_widget::SelfAlign;
        use openapp_widgets::{column, row};
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column()
                    .child(
                        row()
                            .child(
                                column()
                                    .gap(7.0)
                                    .align_self(SelfAlign::Baseline)
                                    .child(leaf("FirstBaseline", 25.0, Some(10.0)))
                                    .child(leaf("SecondBaseline", 50.0, Some(35.0))),
                            )
                            .child(
                                leaf("PeerBaseline", 40.0, Some(20.0))
                                    .align_self(SelfAlign::Baseline),
                            ),
                    )
                    .child(
                        row()
                            .child(
                                leaf("NoTextBaseline", 30.0, None).align_self(SelfAlign::Baseline),
                            )
                            .child(
                                leaf("TextPeerBaseline", 40.0, Some(20.0))
                                    .align_self(SelfAlign::Baseline),
                            ),
                    ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 300.0,
            height: 240.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let bounds = |name| {
            let id = h.find(Query::type_name(name))[0].owner;
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .bounds_for_test_support()
                .get(id)
                .unwrap()
        };
        let first = bounds("FirstBaseline");
        let second = bounds("SecondBaseline");
        let peer = bounds("PeerBaseline");
        assert!(
            (first.origin.y + 10.0 - (peer.origin.y + 20.0)).abs() < 0.01,
            "the nested FIRST leaf supplies the container baseline"
        );
        assert!(
            (second.origin.y + 35.0 - (peer.origin.y + 20.0)).abs() > 10.0,
            "the second leaf is a discriminator, not another matching baseline"
        );
        let blank = bounds("NoTextBaseline");
        let text = bounds("TextPeerBaseline");
        assert!(
            (blank.origin.y + blank.size.height - (text.origin.y + 20.0)).abs() < 0.01,
            "a None baseline uses the bottom edge"
        );
    });
}

fn first_band(frame: &openapp_platform::headless::Frame, r: Rect) -> f32 {
    let scale = frame.scale_factor();
    let mut last = None;
    for y in r.origin.y.ceil() as u32..(r.origin.y + r.size.height).floor() as u32 {
        let dark = (r.origin.x.ceil() as u32..(r.origin.x + r.size.width).floor() as u32)
            .filter(|x| {
                let p = frame.pixel((*x as f32 * scale) as u32, (y as f32 * scale) as u32);
                p[0] < 110 && p[1] < 110 && p[2] < 110
            })
            .count();
        if dark >= 3 {
            last = Some(y);
        } else if last.is_some() {
            break;
        }
    }
    last.expect("non-vacuous glyph ink") as f32
}

#[test]
fn form_label_and_taller_number_with_stepper_share_the_first_ink_baseline() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                form().width(420.0).row(
                    "12,345",
                    openapp_widgets::number_field(openapp_signals::Signal::new(Some(12345_i32)))
                        .height(70.0)
                        .show_steppers(true),
                ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 440.0,
            height: 180.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let label = h
            .find(Query::label("12,345"))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Paragraph)
            .unwrap()
            .bounds
            .unwrap();
        let id = h.find(Query::type_name("NumberField"))[0].owner;
        let field = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .bounds_for_test_support()
            .get(id)
            .unwrap();
        let frame = h.snapshot();
        let label_row = first_band(&frame, label);
        let field_row = first_band(
            &frame,
            Rect::new(
                field.origin.x + 8.0,
                field.origin.y + 4.0,
                70.0,
                field.size.height - 8.0,
            ),
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch9/w5-194/frames/number");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &root, None).unwrap();
        assert!(
            (label_row - field_row).abs() <= 1.0,
            "number first baseline must align: label{label_row}, stepper control{field_row}"
        );
    });
}

#[test]
fn a_baseline_only_change_reflows_at_equal_intrinsic_size() {
    on_main(|| {
        use openapp_widget::SelfAlign;
        use openapp_widgets::row;
        let source = std::rc::Rc::new(std::cell::RefCell::new(None));
        let capture = source.clone();
        let app = WidgetApp::new(move || {
            let baseline = openapp_signals::Signal::new(Some(8.0));
            *capture.borrow_mut() = Some(baseline.clone());
            let mut changed = leaf("ChangingBaseline", 30.0, None);
            changed.baseline = baseline.into();
            WidgetApp::root(
                row()
                    .child(changed.align_self(SelfAlign::Baseline))
                    .child(leaf("FixedBaseline", 40.0, Some(20.0)).align_self(SelfAlign::Baseline)),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 240.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            h.tick();
        }
        let id = h.find(Query::type_name("ChangingBaseline"))[0].owner;
        let before = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .bounds_for_test_support()
            .get(id)
            .unwrap();
        source.borrow().as_ref().unwrap().set(Some(18.0));
        for _ in 0..3 {
            h.tick();
        }
        let after = h
            .app()
            .runtime(h.window_id())
            .unwrap()
            .bounds_for_test_support()
            .get(id)
            .unwrap();
        assert_eq!(
            before.size, after.size,
            "baseline changes no intrinsic dimension"
        );
        assert!((after.origin.y - before.origin.y + 10.0).abs() < 0.01,
            "equal-size memo must still reposition a baseline-aligned item: {before:?} -> {after:?}");
    });
}
