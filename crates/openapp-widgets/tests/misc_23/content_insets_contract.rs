//! Content padding must drive intrinsic measurement and prepared caret geometry.
use openapp_geo::{Insets, Size};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::ComputedStyle;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{HairlineStyle, Runtime, Styled, Widget};
use openapp_widgets::*;
use openapp_widgets_testkit::on_main;
use openapp_widgets_testkit::EditorProbeExt as _;

fn editor(kind: usize, padding: Signal<Insets>) -> Box<dyn Widget> {
    match kind {
        0 => Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "abcdefghij".to_string(),
            )))
            .padding(padding)
            .build(),
        ),
        1 => Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "abcdefghij".to_string(),
            )))
            .padding(padding)
            .build(),
        ),
        2 => Box::new(
            rich_text_field(StyledString::with_text("abcdefghij", RichStyle::plain()))
                .padding(padding)
                .build(),
        ),
        _ => Box::new(
            rich_text_area(StyledString::with_text("abcdefghij", RichStyle::plain()))
                .padding(padding)
                .build(),
        ),
    }
}
fn measurement(kind: usize) {
    on_main(move || {
        let pad = Signal::new(Insets::ZERO);
        let w = editor(kind, pad.clone());
        let theme = ComputedStyle::root_default();
        let measure = |w: &dyn Widget| {
            w.measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(Some(300.0), None))
            .size
        };
        let base = measure(w.as_ref());
        pad.set(Insets {
            top: 11.0,
            bottom: 17.0,
            left: 19.0,
            right: 23.0,
        });
        SignalRuntime::flush();
        let padded = measure(w.as_ref());
        assert_eq!(padded.width, base.width, "definite outer width is retained");
        assert!((padded.height - base.height - 28.0).abs() < 0.01);
        pad.set(Insets::ZERO);
        SignalRuntime::flush();
        assert_eq!(measure(w.as_ref()), base);
    });
}
fn caret(kind: usize) {
    on_main(move || {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let pad = rt.scope_run(|| Signal::new(Insets::ZERO));
        let w = rt.scope_run(|| editor(kind, pad.clone()));
        let id = rt.insert_dyn_scoped(w).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 200.0,
        });
        rt.arena()
            .caret_view_for(id, |v| v.set_position(0))
            .unwrap();
        SignalRuntime::flush();
        rt.prepare_geometry();
        let local = |rt: &Runtime| {
            rt.arena()
                .caret_view_for(id, |v| v.local_rect())
                .flatten()
                .unwrap()
        };
        let before = local(&rt);
        for (x, y) in [(19.0, 11.0), (7.0, 3.0), (0.0, 0.0)] {
            pad.set(Insets {
                left: x,
                right: 13.0,
                top: y,
                bottom: 5.0,
            });
            SignalRuntime::flush();
            rt.prepare_geometry();
            let after = local(&rt);
            assert!((after.origin.x - before.origin.x - x).abs() < 0.01);
            assert!((after.origin.y - before.origin.y - y).abs() < 0.01);
        }
    });
}
macro_rules! editor_tests {
    ($measure:ident,$caret:ident,$kind:expr) => {
        #[test]
        fn $measure() {
            measurement($kind);
        }
        #[test]
        fn $caret() {
            caret($kind);
        }
    };
}
editor_tests!(field_padding_measures, field_padding_moves_caret, 0);
editor_tests!(area_padding_measures, area_padding_moves_caret, 1);
editor_tests!(
    rich_field_padding_measures,
    rich_field_padding_moves_caret,
    2
);
editor_tests!(rich_area_padding_measures, rich_area_padding_moves_caret, 3);

#[test]
fn button_measure_uses_the_same_padding_as_content() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        let theme = ComputedStyle::root_default();
        let base = button("label")
            .style(Style::default().with_padding(Insets::ZERO))
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        let after = button("label")
            .style(Style::default().with_padding(Insets {
                left: 19.0,
                right: 23.0,
                top: 11.0,
                bottom: 17.0,
            }))
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        assert_eq!(after.width - base.width, 42.0);
        assert!((after.height - base.height - 28.0).abs() < 0.01);
    });
}

const BOX: openapp_geo::BoxConstraints = openapp_geo::BoxConstraints {
    min: Size {
        width: 0.0,
        height: 0.0,
    },
    max: Size {
        width: 1000.0,
        height: 1000.0,
    },
};

fn leaf_layout<W: Widget + 'static>(w: impl FnOnce() -> W) -> Size {
    openapp_widgets_testkit::Solve::new(BOX).size(w)
}
/// A fixed 20 × 30 leaf.
struct Fixed;
impl openapp_widget::Renderable for Fixed {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Fixed {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 20.0,
            height: 30.0,
        }))
    }
}
fn container(kind: usize, pad: Signal<Insets>) -> Box<dyn Widget> {
    match kind {
        0 => Box::new(Container::new().padding(pad).body(Fixed)),
        1 => Box::new(GroupBox::new("group").padding(pad).body(Fixed)),
        2 => Box::new(Row::new().padding(pad).child(Fixed)),
        _ => Box::new(Column::new().padding(pad).child(Fixed)),
    }
}
/// Heat 3 / U5-1 b2 — the padding enters each container's solved box, and
/// non-finite / negative edges normalize to zero.
fn container_measure(kind: usize) {
    on_main(move || {
        let pad = Signal::new(Insets::ZERO);
        let solved = |pad: &Signal<Insets>| {
            let pad = pad.clone();
            leaf_layout(move || openapp_widget::build_arena::paint_build(|| container(kind, pad)))
        };
        let base = solved(&pad);
        pad.set(Insets {
            left: 3.0,
            right: 7.0,
            top: 5.0,
            bottom: 11.0,
        });
        SignalRuntime::flush();
        let after = solved(&pad);
        assert_eq!(
            after.width - base.width,
            10.0,
            "kind {kind}: left + right padding widen the solved box"
        );
        assert_eq!(
            after.height - base.height,
            16.0,
            "kind {kind}: top + bottom padding heighten the solved box"
        );
        pad.set(Insets {
            left: f32::NAN,
            right: -7.0,
            top: f32::INFINITY,
            bottom: f32::NEG_INFINITY,
        });
        SignalRuntime::flush();
        assert_eq!(
            solved(&pad),
            base,
            "kind {kind}: non-finite and negative edges normalize to zero"
        );
    });
}

/// A Row / Column fills the box its parent gives it on both axes, so it has
/// no natural box for the padding to widen: its padding is read where it
/// lands — the committed offset of its child in a mounted 1000 × 1000 window.
/// Heat 3 / U5-1 b2.
fn flex_child_offset(kind: usize) {
    on_main(move || {
        let offset = |pad: &Signal<Insets>| {
            let mut runtime = Runtime::new(openapp_platform::WindowId::from_raw(
                std::num::NonZeroU64::new(0x23_5001).unwrap(),
            ));
            let pad = pad.clone();
            let root = runtime.scope_run(move || container(kind, pad));
            let (root_id, _h) = runtime.insert_dyn_scoped(root);
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 1000.0,
                height: 1000.0,
            });
            let mut kids = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root")
                .children(&mut kids);
            let child = runtime
                .bounds_for_test_support()
                .get(kids[0])
                .expect("child placed");
            (child.origin.x, child.origin.y)
        };
        let pad = Signal::new(Insets::ZERO);
        let base = offset(&pad);
        pad.set(Insets {
            left: 3.0,
            right: 7.0,
            top: 5.0,
            bottom: 11.0,
        });
        SignalRuntime::flush();
        let after = offset(&pad);
        assert_eq!(
            (after.0 - base.0, after.1 - base.1),
            (3.0, 5.0),
            "kind {kind}: the leading padding offsets the child"
        );
        pad.set(Insets {
            left: f32::NAN,
            right: -7.0,
            top: f32::INFINITY,
            bottom: f32::NEG_INFINITY,
        });
        SignalRuntime::flush();
        assert_eq!(
            offset(&pad),
            base,
            "kind {kind}: non-finite and negative edges normalize to zero"
        );
    });
}
#[test]
fn container_measurement_normalizes_edges() {
    container_measure(0)
}
#[test]
fn group_box_measurement_normalizes_edges() {
    container_measure(1)
}
#[test]
fn row_measurement_normalizes_edges() {
    flex_child_offset(2)
}
#[test]
fn column_measurement_normalizes_edges() {
    flex_child_offset(3)
}

#[test]
fn image_intrinsic_padding_is_reactive_and_finite() {
    on_main(|| {
        let pad = Signal::new(Insets::ZERO);
        let w = || {
            image(openapp_paint::ImageSource::Bytes(
                openapp_paint::test_support::fixtures::sample_png_bytes(20, 30, [255, 0, 0, 255])
                    .into(),
            ))
            .padding(pad.clone())
        };
        assert_eq!(
            leaf_layout(w),
            Size {
                width: 20.0,
                height: 30.0
            }
        );
        pad.set(Insets::symmetric(5.0, 7.0));
        SignalRuntime::flush();
        assert_eq!(
            leaf_layout(w),
            Size {
                width: 34.0,
                height: 40.0
            }
        );
        pad.set(Insets::uniform(f32::NAN));
        SignalRuntime::flush();
        assert_eq!(
            leaf_layout(w),
            Size {
                width: 20.0,
                height: 30.0
            }
        );
    });
}
/// hairline-parts — CONTRACT CHANGE (approved), not a re-point. The removed
/// four-sided `Divider::inset(Insets)` ADDED its cross-axis sides to the
/// measured size (old: `divider().inset({top 5, bottom 11}).height == 17`,
/// `divider_vertical().inset({left 3, right 7}).width == 11`). The rule is now
/// the `HairlineStyle` part: its `inset` trims ALONG the run only, so the
/// divider's cross size is the rule's thickness and nothing else (room around a
/// rule is layout). Hostile lengths still sanitize: a NaN inset changes
/// nothing; a NaN thickness is no rule at all.
#[test]
fn divider_cross_size_is_the_rule_thickness_and_the_inset_never_adds_to_it() {
    on_main(|| {
        let rule = |t: f32, i: f32| HairlineStyle::new().thickness(t).inset(i);
        assert_eq!(leaf_layout(divider).height, 1.0);
        assert_eq!(leaf_layout(divider_vertical).width, 1.0);
        assert_eq!(
            leaf_layout(|| divider().rule_style(rule(3.0, 20.0))).height,
            3.0
        );
        assert_eq!(
            leaf_layout(|| divider_vertical().rule_style(rule(3.0, 20.0))).width,
            3.0
        );
        assert_eq!(
            leaf_layout(|| divider().rule_style(rule(1.0, f32::NAN))).height,
            1.0
        );
        assert_eq!(
            leaf_layout(|| divider().rule_style(rule(f32::NAN, 0.0))).height,
            0.0
        );
    });
}
#[test]
fn toolbar_invalid_padding_matches_zero_for_overflow() {
    on_main(|| {
        let pad = Signal::new(Insets::ZERO);
        let w = openapp_widget::build_arena::paint_build(|| {
            Toolbar::new()
                .padding(pad.clone())
                .child(Fixed)
                .child(Fixed)
        });
        let before = w.__decide_overflow(&[50.0, 50.0], 120.0);
        pad.set(Insets::uniform(f32::NAN));
        SignalRuntime::flush();
        assert_eq!(w.__decide_overflow(&[50.0, 50.0], 120.0), before);
        pad.set(Insets::symmetric(0.0, 40.0));
        SignalRuntime::flush();
        assert!(w.__decide_overflow(&[50.0, 50.0], 120.0).2);
    });
}
#[test]
fn toggle_button_measurement_honors_asymmetric_base_padding() {
    on_main(|| {
        use openapp_style::{Style, Styleable};
        let theme = ComputedStyle::root_default();
        let base = toggle_button("label", Signal::new(false))
            .style(Style::default().with_padding(Insets::ZERO))
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        let after = toggle_button("label", Signal::new(false))
            .style(Style::default().with_padding(Insets::symmetric(5.0, 7.0)))
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        assert!((after.width - base.width - 14.0).abs() < 0.01);
        assert!((after.height - base.height - 10.0).abs() < 0.01);
    });
}
fn selected_caret(rt: &Runtime, id: openapp_geo::WidgetId, kind: usize) {
    use std::any::Any;
    let arena = rt.arena();
    let w = arena.get(id).unwrap() as &dyn Any;
    let caret = match kind {
        0 => w
            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
            .unwrap()
            .probe()
            .caret(),
        1 => w
            .downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
            .unwrap()
            .probe()
            .caret(),
        2 => w
            .downcast_ref::<RichTextField<StyledString>>()
            .unwrap()
            .probe()
            .caret(),
        _ => w
            .downcast_ref::<RichTextArea<StyledString>>()
            .unwrap()
            .probe()
            .caret(),
    }
    .unwrap();
    caret.set_selection(openapp_text::CaretPos(1)..openapp_text::CaretPos(4));
}
fn selection_padding(kind: usize) {
    on_main(move || {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let pad = rt.scope_run(|| Signal::new(Insets::ZERO));
        let w = rt.scope_run(|| editor(kind, pad.clone()));
        let id = rt.insert_dyn_scoped(w).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 200.0,
        });
        selected_caret(&rt, id, kind);
        SignalRuntime::flush();
        rt.prepare_geometry();
        let sel = |rt: &Runtime| {
            rt.arena()
                .caret_view_for(id, |v| v.selection_rect())
                .flatten()
                .unwrap()
        };
        let before = sel(&rt);
        // Vertical-only changes must update even when wrap width is unchanged.
        for top in [11.0, 3.0, 0.0] {
            pad.set(Insets {
                top,
                ..Insets::ZERO
            });
            SignalRuntime::flush();
            let flushes = rt.boundary_flush_count_for_test();
            rt.prepare_geometry();
            let after = sel(&rt);
            assert!((after.origin.y - before.origin.y - top).abs() < 0.01);
            assert_eq!(after.origin.x, before.origin.x);
            assert_eq!(after.size, before.size);
            assert_eq!(rt.boundary_flush_count_for_test(), flushes);
            let walks = rt.geometry_walk_count_for_test();
            rt.prepare_geometry();
            assert_eq!(rt.geometry_walk_count_for_test(), walks);
        }
    });
}
#[test]
fn field_selection_padding_updates_without_rewrap() {
    selection_padding(0)
}
#[test]
fn area_selection_padding_updates_without_rewrap() {
    selection_padding(1)
}
#[test]
fn rich_field_selection_padding_updates_without_rewrap() {
    selection_padding(2)
}
#[test]
fn rich_area_selection_padding_updates_without_rewrap() {
    selection_padding(3)
}

struct PreparedProbe(
    std::rc::Rc<std::cell::Cell<Option<openapp_geo::space::Rect<openapp_geo::space::Committed>>>>,
);
impl openapp_widget::Renderable for PreparedProbe {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PreparedProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 20.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::prepare())
    }
    fn prepare_geometry(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        assert!(
            ctx.arena.get(ctx.widget_id()).is_some(),
            "preparation belongs to the registered probe"
        );
        self.0.set(Some(bounds));
    }
}
fn mounted_container(group: bool, rtl: bool) {
    on_main(move || {
        use openapp_geo::LayoutDirection;
        use openapp_widget::Sizable;
        let seen = std::rc::Rc::new(std::cell::Cell::new(None));
        let padding = Insets {
            left: 5.0,
            right: 11.0,
            top: 7.0,
            bottom: 13.0,
        };
        let observed = seen.clone();
        let app = openapp_widget::WidgetApp::new_once(move || {
            openapp_widget::WidgetApp::root({
                let w: Box<dyn Widget> = if group {
                    Box::new(
                        GroupBox::new("g")
                            .padding(padding)
                            .width(100.0)
                            .height(80.0)
                            .body(PreparedProbe(observed)),
                    )
                } else {
                    Box::new(
                        Container::new()
                            .padding(padding)
                            .padding_start(9.0)
                            .padding_end(3.0)
                            .width(100.0)
                            .height(80.0)
                            .body(PreparedProbe(observed)),
                    )
                };
                Container::new()
                    .padding(Insets {
                        left: 10.0,
                        top: 20.0,
                        ..Insets::ZERO
                    })
                    .body(w)
            })
        })
        .theme(Signal::new(openapp_style::Theme::light()));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 110.0,
            height: 100.0,
        })
        .unpainted()
        .install(app);
        let window = h.window_id();
        h.app_mut().set_layout_direction(
            window,
            if rtl {
                LayoutDirection::Rtl
            } else {
                LayoutDirection::Ltr
            },
        );
        h.tick_until_idle();
        let expected = if group {
            openapp_geo::space::Rect::new(16.0, 28.0, 82.0, 58.0)
        } else {
            openapp_geo::space::Rect::new(if rtl { 18.0 } else { 24.0 }, 27.0, 72.0, 60.0)
        };
        assert_eq!(seen.get(), Some(expected));
    });
}
#[test]
fn mounted_container_ltr_includes_logical_padding() {
    mounted_container(false, false)
}
#[test]
fn mounted_container_rtl_includes_logical_padding() {
    mounted_container(false, true)
}
#[test]
fn literal_container_oversized_padding_stays_in_bounds() {
    literal_oversized_content_insets(false)
}
#[test]
fn mounted_group_box_prepares_its_padded_child() {
    mounted_container(true, false)
}
#[test]
fn literal_group_box_oversized_padding_stays_in_bounds() {
    literal_oversized_content_insets(true)
}

// These are literal-allocation arithmetic controls. A layout solve includes the
// requested reservations in natural size; it is not the handed 100x80 box that
// the former detached preparation test supplied. Read the real declaration,
// then verify its bounded content rectangle without a pending-child walk.
fn literal_oversized_content_insets(group: bool) {
    on_main(move || {
        let widget: Box<dyn Widget> = if group {
            Box::new(GroupBox::new("g").padding(Insets::uniform(1000.0)))
        } else {
            Box::new(
                Container::new()
                    .padding(Insets::uniform(1000.0))
                    .padding_start(9.0)
                    .padding_end(3.0),
            )
        };
        let Some(openapp_widget::TaffyStyleContribution::FillContainer {
            border,
            padding,
            padding_start,
            padding_end,
            ..
        }) = widget.as_ref().taffy_style_contribution()
        else {
            panic!("the widget must declare its real border and padding");
        };
        let padding = openapp_geo::ContentInsets::directed(
            padding,
            padding_start,
            padding_end,
            openapp_geo::LayoutDirection::Ltr,
        );
        let insets = openapp_geo::BoxInsets::new(border, padding.edges());
        let bounds: openapp_geo::space::Rect<openapp_geo::space::Committed> =
            openapp_geo::space::Rect::new(10.0, 20.0, 100.0, 80.0);
        let expected = if group {
            openapp_geo::space::Rect::new(109.0, 99.0, 0.0, 0.0)
        } else {
            openapp_geo::space::Rect::new(110.0, 100.0, 0.0, 0.0)
        };
        assert_eq!(insets.content_rect(bounds), expected);
        let shortfall = insets.shortfall(bounds.size);
        assert!(
            shortfall.width > 0.0 && shortfall.height > 0.0,
            "the literal box really is undersized"
        );
    });
}

fn oversized_editor(kind: usize) {
    on_main(move || {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let pad = rt.scope_run(|| Signal::new(Insets::ZERO));
        let w = rt.scope_run(|| editor(kind, pad.clone()));
        let id = rt.insert_dyn_scoped(w).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 200.0,
        });
        rt.arena()
            .caret_view_for(id, |v| v.set_position(0))
            .unwrap();
        SignalRuntime::flush();
        rt.prepare_geometry();
        let local = |rt: &Runtime| rt.arena().caret_view_for(id, |v| v.local_rect()).flatten();
        let before = local(&rt).unwrap();
        pad.set(Insets::uniform(10000.0));
        SignalRuntime::flush();
        rt.prepare_geometry();
        let bounds = rt.bounds_for_test_support().get(id).unwrap();
        if let Some(caret) = local(&rt) {
            assert!(caret.origin.x.is_finite() && caret.origin.y.is_finite());
            assert!(caret.origin.x <= bounds.size.width + 1.0);
            assert!(caret.origin.y <= bounds.size.height + 1.0);
        }
        pad.set(Insets::ZERO);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(local(&rt), Some(before));
    });
}
#[test]
fn field_oversized_padding_recovers() {
    oversized_editor(0)
}
#[test]
fn area_oversized_padding_recovers() {
    oversized_editor(1)
}
#[test]
fn rich_field_oversized_padding_recovers() {
    oversized_editor(2)
}
#[test]
fn rich_area_oversized_padding_recovers() {
    oversized_editor(3)
}

fn wrapping_padding(rich: bool) {
    on_main(move || {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut rt = Runtime::new(openapp_platform::WindowId::MAIN);
        let text = "alpha beta gamma delta";
        let pad = rt.scope_run(|| Signal::new(Insets::ZERO));
        let w: Box<dyn Widget> = rt.scope_run(|| {
            if rich {
                Box::new(
                    rich_text_area(StyledString::with_text(text, RichStyle::plain()))
                        .padding(pad.clone())
                        .build(),
                ) as Box<dyn Widget>
            } else {
                Box::new(
                    text_area(EditHistory::new(openapp_text::GapBuffer::from(
                        text.to_string(),
                    )))
                    .padding(pad.clone())
                    .build(),
                )
            }
        });
        let id = rt.insert_dyn_scoped(w).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 200.0,
        });
        {
            let arena = rt.arena();
            let w = arena.get(id).unwrap() as &dyn std::any::Any;
            let caret = if rich {
                w.downcast_ref::<RichTextArea<StyledString>>()
                    .unwrap()
                    .probe()
                    .caret()
            } else {
                w.downcast_ref::<TextArea<EditHistory<openapp_text::GapBuffer>>>()
                    .unwrap()
                    .probe()
                    .caret()
            }
            .unwrap();
            caret.set_selection(openapp_text::CaretPos(0)..openapp_text::CaretPos(text.len()));
        }
        SignalRuntime::flush();
        rt.prepare_geometry();
        let selection = |rt: &Runtime| {
            rt.arena()
                .caret_view_for(id, |v| v.selection_rect())
                .flatten()
                .unwrap()
        };
        let before = selection(&rt);
        pad.set(Insets {
            right: 440.0,
            ..Insets::ZERO
        });
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert!(
            selection(&rt).size.height > before.size.height,
            "narrow content must rewrap selection geometry"
        );
        pad.set(Insets::ZERO);
        SignalRuntime::flush();
        rt.prepare_geometry();
        assert_eq!(selection(&rt), before);
    });
}
#[test]
fn area_padding_rewraps_prepared_text() {
    wrapping_padding(false)
}
#[test]
fn rich_area_padding_rewraps_prepared_text() {
    wrapping_padding(true)
}
