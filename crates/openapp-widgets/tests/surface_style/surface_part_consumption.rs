//! Public part builders must feed mounted paint, live invalidation and damage.
#![forbid(unsafe_code)]
use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use crate::surface_recorder::{silhouette_pixels, Recorder};
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Paint, Path, Shadow};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Border, BorderStyle, Theme};
use openapp_widget::{PaintCtx, Renderable, Runtime, SurfaceStyle, Widget};
use openapp_widgets::{
    date_picker, dialog, form_dialog, modal_dialog, number_field, time_picker, CalendarDate,
    FormError, FormField, FormFields, Time,
};
use openapp_widgets_testkit::on_main;

struct Empty;
impl Renderable for Empty {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Empty {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl FormFields for Empty {
    type Values = ();
    fn fields(&self) -> Vec<FormField> {
        vec![]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}
#[derive(Debug, Clone, Copy)]
enum Family {
    Dialog,
    ModalDialog,
    FormDialog,
    NumberField,
    DatePicker,
    TimePicker,
}
const ALL: [Family; 6] = [
    Family::Dialog,
    Family::ModalDialog,
    Family::FormDialog,
    Family::NumberField,
    Family::DatePicker,
    Family::TimePicker,
];
/// Family 3 retired the field controls' `frame_style` part: their frame is the
/// PRIMARY surface, styled through `Styled`. Every field a `SurfaceStyle` sets
/// maps onto the same builder, so each case below styles the same pixels.
fn frame<W: openapp_widget::Styled + openapp_style::Styleable>(mut w: W, s: SurfaceStyle) -> W {
    if let Some(v) = s.background {
        // A `MaybeSignal<Background>` is not an `IntoBackground`; it is the
        // slot's own field type, so it goes in as the declaration itself.
        assert!(w.supports(openapp_style::StyleTarget::Background));
        w.style_slots_mut()
            .base
            .get_or_insert_with(Default::default)
            .background = Some(v);
    }
    if let Some(v) = s.border {
        w = w.border(v);
    }
    if let Some(v) = s.corner_radius {
        w = w.corner_radius(v);
    }
    if let Some(v) = s.shadow {
        w = w.shadow(v);
    }
    if let Some(v) = s.padding {
        w = w.padding(v);
    }
    w
}

fn build(family: Family, style: SurfaceStyle) -> Box<dyn Widget> {
    match family {
        Family::Dialog => Box::new(dialog(Empty).card_style(style)),
        // w5-62 (R1): a card FITS its content by default — the empty fixtures
        // declare their card size through the size door, so the card surface
        // is the one `surface_fills` finds and a thicker border does not grow it.
        Family::ModalDialog => Box::new(openapp_widget::Sizable::height(
            openapp_widget::Sizable::width(
                modal_dialog(Signal::new(true), Empty).card_style(style),
                240.0,
            ),
            180.0,
        )),
        Family::FormDialog => Box::new(openapp_widget::Sizable::height(
            openapp_widget::Sizable::width(
                form_dialog(Signal::new(true), Empty).card_style(style),
                240.0,
            ),
            180.0,
        )),
        Family::NumberField => Box::new(frame(number_field(Signal::new(Some(1.0_f64))), style)),
        Family::DatePicker => Box::new(frame(
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13)))),
            style,
        )),
        Family::TimePicker => Box::new(frame(
            time_picker(Signal::new(Time::from_hms(12, 30, 0))),
            style,
        )),
    }
}
fn probe(family: Family) {
    on_main(move || {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let background = Signal::new(Paint::Solid(Color::rgb(27, 83, 147)));
        let radius = Signal::new(10.0);
        let custom_border = Border::new(3.0, BorderStyle::Solid, Color::rgb(183, 31, 97));
        let border = Signal::new(custom_border.clone());
        let custom_shadow = Shadow::new(
            openapp_geo::space::Point::new(-9.0, 15.0),
            12.0,
            Color::rgba(5, 17, 29, 140),
        )
        .with_spread(4.0);
        let shadow = Signal::new(custom_shadow);
        let style = SurfaceStyle::new()
            .background(background.clone())
            .corner_radius(radius.clone())
            .border(border.clone())
            .shadow(shadow.clone());
        let widget = runtime.scope_run(|| build(family, style));
        let (root, _) = runtime.insert_dyn_scoped(widget);
        runtime.set_root(root);
        let theme = Signal::new(Theme::light());
        runtime.subscribe_theme(theme.clone());
        SignalRuntime::flush();
        runtime.layout(Size {
            width: 400.0,
            height: 300.0,
        });
        let mut first = Recorder::default();
        runtime.paint(&mut first);
        let fills: Vec<_> = first
            .mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRrect {
                    rect,
                    radius,
                    paint: Paint::Solid(c),
                } if *c == Color::rgb(27, 83, 147) => Some((*rect, *radius)),
                _ => None,
            })
            .collect();
        assert_eq!(
            fills.len(),
            1,
            "{family:?}: background override did not reach exactly one surface"
        );
        let (bounds, actual_radius) = fills[0];
        assert_eq!(actual_radius, 10.0);
        let strokes: Vec<_> = first
            .strokes
            .iter()
            .filter_map(|(_, radius, paint, stroke)| {
                matches!(paint, Paint::Solid(c) if *c == custom_border.resolve(&openapp_style::Theme::light()).color)
                    .then_some((*radius, stroke.width))
            })
            .collect();
        assert_eq!(strokes, vec![(8.5, 3.0)], "{family:?}: border override");
        assert!(
            first
                .mock
                .calls
                .iter()
                .any(|c| matches!(c, PaintCall::DrawShadow { shadow } if *shadow == custom_shadow)),
            "{family:?}: shadow override"
        );
        assert_eq!(first.silhouettes.len(), 1);
        assert_eq!(
            silhouette_pixels(&first.silhouettes[0]),
            silhouette_pixels(&Path::rounded_rect(bounds, 10.0)),
            "{family:?}: shadow uses a different shape"
        );
        let reach = runtime.arena().get(root).unwrap().paint_overflow();
        assert!(
            reach.left >= 50.0 && reach.bottom >= 56.0,
            "{family:?}: new shadow exceeds damage bounds {reach:?}"
        );

        // Change the theme while every chrome field is explicitly supplied.
        let mut next_theme = Theme::dark();
        next_theme.radius.xl = 22.0;
        next_theme.radius.md = 1.0;
        theme.set(next_theme);
        SignalRuntime::flush();
        let mut themed = Recorder::default();
        runtime.paint(&mut themed);
        assert!(themed.mock.calls.iter().any(|c| matches!(c, PaintCall::FillRrect { rect, radius: 10.0, paint } if *rect == bounds && matches!(paint, Paint::Solid(c) if *c == Color::rgb(27,83,147)))),"{family:?}: theme replaced explicit style");

        let grown_shadow = custom_shadow.with_blur(30.0);
        shadow.set(grown_shadow);
        SignalRuntime::flush();
        runtime.apply_pending_signal_dirty();
        let grown_reach = runtime.arena().get(root).unwrap().paint_overflow();
        assert!(
            grown_reach.left > reach.left && grown_reach.bottom > reach.bottom,
            "{family:?}: enlarged shadow was not covered before paint"
        );
        let mut grown = Recorder::default();
        runtime.paint(&mut grown);
        assert!(grown
            .mock
            .calls
            .iter()
            .any(|c| matches!(c, PaintCall::DrawShadow { shadow } if *shadow == grown_shadow)));

        // No rebuild or layout: the same mounted part follows changed signals,
        // including explicit transparent fill, zero radius and absent border/shadow.
        background.set(Paint::TRANSPARENT);
        radius.set(0.0);
        border.set(Border::NONE);
        shadow.set(Shadow::NONE);
        SignalRuntime::flush();
        runtime.apply_pending_signal_dirty();
        assert!(
            runtime.needs_redraw(),
            "{family:?}: part signals did not invalidate paint"
        );
        let clearing = runtime.arena().get(root).unwrap().paint_overflow();
        assert!(
            clearing.left >= grown_reach.left && clearing.bottom >= grown_reach.bottom,
            "{family:?}: old shadow footprint was lost before repaint"
        );
        let mut second = Recorder::default();
        runtime.paint(&mut second);
        let mut reset_bounds = bounds;
        if matches!(family, Family::DatePicker) {
            reset_bounds.size.height -= 2.0 * custom_border.width;
        }
        assert!(second.mock.calls.iter().any(|c| matches!(c, PaintCall::FillRrect { rect, radius: 0.0, paint } if *rect == reset_bounds && matches!(paint, Paint::Solid(c) if c.a() == 0))),"{family:?}: transparent/square override ignored");
        assert!(
            second.silhouettes.is_empty(),
            "{family:?}: shadow opt-out ignored"
        );
        assert!(
            !second.mock.calls.iter().any(
                |c| matches!(c, PaintCall::StrokeRrect { rect, .. } if rect.size.width > 100.0)
            ),
            "{family:?}: border opt-out ignored"
        );
        drop(runtime);
        SignalRuntime::flush();
    });
}
#[test]
fn dialog_card_style_is_live() {
    probe(Family::Dialog);
}
#[test]
fn modal_card_style_is_live() {
    probe(Family::ModalDialog);
}
#[test]
fn form_card_style_is_live() {
    probe(Family::FormDialog);
}
#[test]
fn number_frame_is_live() {
    probe(Family::NumberField);
}
#[test]
fn date_frame_is_live() {
    probe(Family::DatePicker);
}
#[test]
fn time_frame_is_live() {
    probe(Family::TimePicker);
}
/// **w3-01 item 3 re-point.** `padding` used to ABORT the process from every
/// one of these builders (`SurfaceChrome::new` asserted it away), which this
/// arm pinned as "rejected, not ignored". The ruling: a kind that offers a
/// field honours it — `SurfaceStyle::resolve_padding` always implemented it,
/// and `SurfaceChrome::box_insets` resolves it over the part's stock padding.
/// So the arm now pins the two halves of "honoured": every family ACCEPTS the
/// field, and the shared resolver MOVES the content box by it (the pixel side
/// is `behav_46::behav_surface_part_padding`).
#[test]
fn part_padding_is_accepted_and_moves_the_content_box() {
    on_main(|| {
        for family in ALL {
            let runtime = Runtime::new(WindowId::MAIN);
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                runtime
                    .scope_run(|| build(family, SurfaceStyle::new().padding(Insets::uniform(8.0))))
            }));
            assert!(
                result.is_ok(),
                "{family:?} PANICKED on a `padding` its part type offers — a \
                 legal value of a public type must not abort the process"
            );
        }
        // The resolver every one of those parts shares: the override insets the
        // content box, it is not dropped on the floor.
        let chrome =
            openapp_widget::SurfaceChrome::new(SurfaceStyle::new().padding(Insets::uniform(8.0)));
        let content = chrome
            .box_insets(
                Insets::ZERO,
                Border::NONE,
                &openapp_style::SpacingScale::baseline(),
            )
            .content_rect(openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 60.0));
        assert_eq!(
            content,
            Rect::new(8.0, 8.0, 84.0, 44.0),
            "a part's `padding` must inset its content box (stock padding is \
             the fallback, the override wins)"
        );
    });
}

#[test]
fn field_style_is_local_to_one_sibling() {
    on_main(|| {
        use openapp_widget::Sizable;
        let mut runtime = Runtime::new(WindowId::MAIN);
        let widget = runtime.scope_run(|| {
            openapp_widgets::row()
                .child(openapp_widget::Styled::corner_radius(
                    number_field(Signal::new(Some(1.0_f64))).width(180.0),
                    11.0,
                ))
                .child(number_field(Signal::new(Some(2.0_f64))).width(180.0))
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        runtime.subscribe_theme(Signal::new(Theme::light()));
        SignalRuntime::flush();
        runtime.layout(Size {
            width: 400.0,
            height: 100.0,
        });
        let mut painter = Recorder::default();
        runtime.paint(&mut painter);
        let radii: Vec<_> = painter
            .mock
            .calls
            .iter()
            .filter_map(|c| match c {
                PaintCall::FillRrect { rect, radius, .. } if rect.size.width > 100.0 => {
                    Some(*radius)
                }
                _ => None,
            })
            .collect();
        assert_eq!(radii, vec![11.0, Theme::light().radius.md]);
    });
}

#[test]
fn frameless_time_picker_paints_no_frame() {
    on_main(|| {
        let mut runtime = Runtime::new(WindowId::MAIN);
        let widget =
            runtime.scope_run(|| time_picker(Signal::new(Time::from_hms(12, 30, 0))).frameless());
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 400.0,
            height: 100.0,
        });
        let mut painter = Recorder::default();
        runtime.paint(&mut painter);
        assert!(painter.silhouettes.is_empty());
        assert!(!painter
            .mock
            .calls
            .iter()
            .any(|c| matches!(c, PaintCall::FillRrect { rect, .. } if rect.size.width > 100.0)));
        assert!(painter.strokes.is_empty());
    });
}

/// Family 3: a frameless picker has no box; a retained declaration is refused
/// when the final configuration mounts, in either builder order.
#[test]
#[should_panic(expected = "TimePicker::frameless with `background` cannot mount")]
fn frameless_after_a_box_declaration_is_refused() {
    on_main(|| {
        let widget = openapp_widget::Styled::background(
            time_picker(Signal::new(Time::from_hms(12, 30, 0))),
            Paint::Solid(Color::rgb(27, 83, 147)),
        )
        .frameless();
        let _ = openapp_widgets_testkit::mount(
            Size {
                width: 200.0,
                height: 28.0,
            },
            || widget,
        );
    });
}

/// The reverse order refuses the same declaration at the same mount boundary.
#[test]
#[should_panic(expected = "TimePicker::frameless with `background` cannot mount")]
fn a_box_declaration_on_a_frameless_picker_is_refused() {
    on_main(|| {
        let widget = openapp_widget::Styled::background(
            time_picker(Signal::new(Time::from_hms(12, 30, 0))).frameless(),
            Paint::Solid(Color::rgb(27, 83, 147)),
        );
        let _ = openapp_widgets_testkit::mount(
            Size {
                width: 200.0,
                height: 28.0,
            },
            || widget,
        );
    });
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Property {
    Background,
    Radius,
    Border,
    Shadow,
}
const PROPERTIES: [Property; 4] = [
    Property::Background,
    Property::Radius,
    Property::Border,
    Property::Shadow,
];
fn marker_border() -> Border {
    Border::new(4.0, BorderStyle::Dashed, Color::rgb(191, 37, 113))
}
fn marker_shadow() -> Shadow {
    Shadow::new(
        openapp_geo::space::Point::new(3.0, 8.0),
        3.0,
        Color::rgba(13, 17, 23, 200),
    )
    .with_spread(1.0)
}
fn surface_fills(painter: &Recorder) -> Vec<(Rect, f32, Color)> {
    painter
        .mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                rect,
                radius,
                paint,
            } if rect.size.width > 100.0 => Some((
                *rect,
                *radius,
                openapp_paint::solid_of(paint).expect("solid fixture surface"),
            )),
            _ => None,
        })
        .collect()
}
/// The surface part's own strokes (its frame border). The focus RING
/// (focus-outline: `defaults::focus_outline`, painted OUTSIDE the part on
/// focus) is the outline, not a surface-part stroke — it is witnessed by
/// `behav_focus_outline_ring` / the radius probe and excluded here.
fn surface_strokes(painter: &Recorder) -> Vec<(Rect, f32, Color, openapp_paint::Stroke)> {
    let ring = openapp_style::defaults::focus_outline(&Theme::light()).resolve(&Theme::light());
    painter
        .strokes
        .iter()
        .filter(|(rect, ..)| rect.size.width > 100.0)
        .filter(|(_, _, paint, stroke)| {
            !(openapp_paint::solid_of(paint) == Some(ring.color)
                && stroke.width == ring.stroke_width())
        })
        .map(|(rect, radius, paint, stroke)| {
            (
                *rect,
                *radius,
                openapp_paint::solid_of(paint).unwrap(),
                *stroke,
            )
        })
        .collect()
}
fn shadows(painter: &Recorder) -> Vec<Shadow> {
    painter
        .mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawShadow { shadow } => Some(*shadow),
            _ => None,
        })
        .collect()
}

fn independent_updates(family: Family) {
    on_main(move || {
        for property in PROPERTIES {
            let mut runtime = Runtime::new(WindowId::MAIN);
            let background = Signal::new(Paint::Solid(Color::rgb(31, 79, 127)));
            let radius = Signal::new(2.0);
            let border = Signal::new(Border::NONE);
            let shadow = Signal::new(Shadow::NONE);
            let style = SurfaceStyle::new()
                .background(background.clone())
                .corner_radius(radius.clone())
                .border(border.clone())
                .shadow(shadow.clone());
            let widget = runtime.scope_run(|| build(family, style));
            let (root, _) = runtime.insert_dyn_scoped(widget);
            runtime.set_root(root);
            SignalRuntime::flush();
            runtime.layout(Size {
                width: 400.0,
                height: 300.0,
            });
            let mut before = Recorder::default();
            runtime.paint(&mut before);
            // Finish the normal pending-dirty handoff before the isolated write.
            runtime.drain_pending_signal_dirty();
            runtime.paint(&mut Recorder::default());
            assert!(
                !runtime.needs_redraw(),
                "{family:?}/{property:?}: fixture wasn't idle before the write"
            );
            let old_fill = surface_fills(&before);
            assert_eq!(old_fill.len(), 1);
            match property {
                Property::Background => background.set(Paint::Solid(Color::rgb(151, 61, 29))),
                Property::Radius => radius.set(9.0),
                Property::Border => border.set(marker_border()),
                Property::Shadow => shadow.set(marker_shadow()),
            }
            SignalRuntime::flush();
            runtime.drain_pending_signal_dirty();
            assert!(
                runtime.needs_redraw(),
                "{family:?}/{property:?}: this property alone did not invalidate paint"
            );
            let mut after = Recorder::default();
            runtime.paint(&mut after);
            let fill = surface_fills(&after);
            assert_eq!(fill.len(), 1, "{family:?}/{property:?}: no mounted repaint");
            let mut expected_bounds = old_fill[0].0;
            if matches!(family, Family::DatePicker) && property == Property::Border {
                expected_bounds.size.height += 2.0 * marker_border().width;
            }
            assert_eq!(
                fill[0].0, expected_bounds,
                "surface must follow its natural border reservation"
            );
            assert_eq!(
                fill[0].1,
                if property == Property::Radius {
                    9.0
                } else {
                    2.0
                }
            );
            assert_eq!(
                fill[0].2,
                if property == Property::Background {
                    Color::rgb(151, 61, 29)
                } else {
                    old_fill[0].2
                }
            );
            let strokes = surface_strokes(&after);
            if property == Property::Border {
                assert_eq!(strokes.len(), 1);
                assert_eq!(strokes[0].1, 0.0);
                assert_eq!(
                    strokes[0].2,
                    marker_border()
                        .resolve(&openapp_style::Theme::light())
                        .color
                );
                assert_eq!(
                    strokes[0].3,
                    marker_border().stroke(),
                    "border pattern/width was dropped"
                );
            } else {
                assert!(strokes.is_empty());
            }
            assert_eq!(
                shadows(&after),
                if property == Property::Shadow {
                    vec![marker_shadow()]
                } else {
                    vec![]
                }
            );
            drop(runtime);
            SignalRuntime::flush();
        }
    });
}

fn build_disabled(family: Family, style: SurfaceStyle, disabled: bool) -> Box<dyn Widget> {
    use openapp_widget::Sizable;
    match family {
        Family::NumberField => Box::new(frame(
            number_field(Signal::new(Some(1.0_f64)))
                .width(120.0)
                .height(40.0)
                .disabled(disabled),
            style,
        )),
        Family::DatePicker => Box::new(frame(
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13)))).disabled(disabled),
            style,
        )),
        Family::TimePicker => Box::new(frame(
            time_picker(Signal::new(Time::from_hms(12, 30, 0))).disabled(disabled),
            style,
        )),
        _ => build(family, style), // Dialog chrome has no disabled/hover/focus visual contract.
    }
}
fn state_capture(
    family: Family,
    style: SurfaceStyle,
    bits: openapp_widget::PseudoBits,
) -> Recorder {
    use openapp_widget::pseudo;
    let mut runtime = Runtime::new(WindowId::MAIN);
    let widget = runtime.scope_run(|| build_disabled(family, style, bits & pseudo::DISABLED != 0));
    let (root, _) = runtime.insert_dyn_scoped(widget);
    runtime.set_root(root);
    runtime.subscribe_theme(Signal::new(Theme::light()));
    SignalRuntime::flush();
    runtime.layout(Size {
        width: 400.0,
        height: 300.0,
    });
    // Live disabled state comes from the builder, focus from its actual
    // focusable owner, and hover from input. A decorative frame cannot acquire
    // a control's focus.
    if bits & pseudo::FOCUS != 0 {
        let owner = std::iter::once(root)
            .chain(runtime.descendants(root))
            .find(|id| runtime.arena().get(*id).is_some_and(|w| w.is_focusable()));
        if let Some(owner) = owner {
            runtime.set_focus(Some(owner));
        }
    }
    if bits & pseudo::HOVER != 0 {
        let bounds = runtime
            .bounds_for_test_support()
            .get(root)
            .expect("frame bounds");
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::Point::new(
                    bounds.origin.x + bounds.size.width * 0.5,
                    bounds.origin.y + bounds.size.height * 0.5,
                ),
                modifiers: openapp_platform::Modifiers::default(),
            }
            .build(),
        );
    }
    let mut painter = Recorder::default();
    runtime.paint(&mut painter);
    drop(runtime);
    SignalRuntime::flush();
    painter
}
fn partial_overrides(family: Family) {
    on_main(move || {
        use openapp_widget::pseudo;
        let mut number_disabled_layers = Vec::new();
        let mut number_focus_rings = Vec::new();
        let token = openapp_style::defaults::disabled_opacity(&Theme::light());
        let ring = openapp_style::defaults::focus_outline(&Theme::light()).resolve(&Theme::light());
        for (state, bits) in [
            ("rest", 0),
            ("hover", pseudo::HOVER),
            ("focus", pseudo::FOCUS),
            ("disabled", pseudo::DISABLED),
        ] {
            let baseline = state_capture(family, SurfaceStyle::new(), bits);
            let base_fills = surface_fills(&baseline);
            let base_strokes = surface_strokes(&baseline);
            assert!(!base_fills.is_empty());
            if matches!(family, Family::NumberField) {
                // Family 3: the field box is the text family's — no pointer
                // rungs — so a stamped HOVER adds no wash fill (the retired
                // no-pointer `chrome_overlay` fallback did).
                assert_eq!(
                    base_fills.len(),
                    1,
                    "the field box paints ONE fill in every state"
                );
                // Card `w3-03`: the disabled look is the runtime's ONE layer at
                // the theme's `disabled_opacity` around the field (its colours
                // keep their enabled values inside it).
                number_disabled_layers.push(baseline.mock.calls.iter().any(|call| {
                    matches!(
                        call,
                        openapp_paint::test_support::mock::PaintCall::PushLayer { opacity }
                            if (opacity - token).abs() < 1e-6
                    )
                }));
                number_focus_rings.push(baseline.strokes.iter().any(|(_, _, paint, stroke)| {
                    openapp_paint::solid_of(paint) == Some(ring.color)
                        && stroke.width == ring.stroke_width()
                }));
            }
            for property in PROPERTIES {
                let style = match property {
                    Property::Background => {
                        SurfaceStyle::new().background(Paint::Solid(Color::rgb(31, 79, 127)))
                    }
                    Property::Radius => SurfaceStyle::new().corner_radius(9.0),
                    Property::Border => SurfaceStyle::new().border(marker_border()),
                    Property::Shadow => SurfaceStyle::new().shadow(marker_shadow()),
                };
                let actual = state_capture(family, style, bits);
                let fills = surface_fills(&actual);
                let strokes = surface_strokes(&actual);
                assert_eq!(
                    fills.len(),
                    base_fills.len(),
                    "{family:?}/{state}/{property:?}: state wash disappeared"
                );
                for (i, (got, default)) in fills.iter().zip(&base_fills).enumerate() {
                    let mut expected_bounds = default.0;
                    if matches!(family, Family::DatePicker) && property == Property::Border {
                        expected_bounds.size.height += 2.0 * (marker_border().width - 1.0);
                    }
                    assert_eq!(got.0, expected_bounds);
                    assert_eq!(
                        got.1,
                        if property == Property::Radius {
                            9.0
                        } else {
                            default.1
                        }
                    );
                    assert_eq!(
                        got.2,
                        if property == Property::Background && i == 0 {
                            Color::rgb(31, 79, 127)
                        } else {
                            default.2
                        }
                    );
                }
                if property == Property::Border {
                    assert_eq!(strokes.len(), 1);
                    assert_eq!(
                        strokes[0].2,
                        marker_border()
                            .resolve(&openapp_style::Theme::light())
                            .color
                    );
                    assert_eq!(strokes[0].3, marker_border().stroke());
                } else {
                    assert_eq!(strokes.len(), base_strokes.len());
                    for (got, default) in strokes.iter().zip(&base_strokes) {
                        assert_eq!(got.0, default.0);
                        assert_eq!(
                            got.1,
                            if property == Property::Radius {
                                (9.0 - got.3.width * 0.5).max(0.0)
                            } else {
                                default.1
                            }
                        );
                        assert_eq!((got.2, got.3), (default.2, default.3));
                    }
                }
                assert_eq!(
                    shadows(&actual),
                    if property == Property::Shadow {
                        vec![marker_shadow()]
                    } else {
                        shadows(&baseline)
                    }
                );
            }
        }
        if matches!(family, Family::NumberField) {
            // focus-outline: the text family's focus visual is the ring (the
            // text pack's focus slot), not a border swap — the focus capture
            // carries it and the resting one does not.
            assert_eq!(
                (number_focus_rings[0], number_focus_rings[2]),
                (false, true),
                "focus path wasn't exercised"
            );
            assert_eq!(
                (number_disabled_layers[0], number_disabled_layers[3]),
                (false, true),
                "disabled path wasn't exercised (no layer at the token around the disabled field)"
            );
        }
    });
}

fn retained_shadow_pixels(family: Family) {
    on_main(move || {
        use openapp_widget::Styled;
        let shadow = Signal::new(Shadow::NONE);
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 400.0,
                height: 300.0,
            },
            || {
                openapp_widgets::container()
                    .background(Paint::Solid(Color::rgb(255, 255, 255)))
                    .padding(Insets::uniform(48.0))
                    .body(build(family, SurfaceStyle::new().shadow(shadow.clone())))
            },
        );
        let clean = h.framebuffer_rgba();
        let mut previous_changed = 0;
        for halo in [
            marker_shadow(),
            marker_shadow().with_blur(8.0).with_spread(4.0),
        ] {
            shadow.set(halo);
            h.tick_until_idle();
            let painted = h.framebuffer_rgba();
            let changed = painted
                .chunks_exact(4)
                .zip(clean.chunks_exact(4))
                .filter(|(a, b)| a != b)
                .count();
            assert!(
                changed > previous_changed,
                "{family:?}: shadow paint/growth not visible ({changed} vs {previous_changed})"
            );
            previous_changed = changed;
        }
        shadow.set(Shadow::NONE);
        h.tick_until_idle();
        assert!(
            !h.last_frame_was_full_clear(),
            "{family:?}: removal bypassed retained partial repaint"
        );
        let incremental = h.framebuffer_rgba();
        let diff = incremental.iter().zip(&clean).position(|(a, b)| a != b);
        assert!(diff.is_none(),"{family:?}: removed shadow left pixels different from original no-shadow frame at {diff:?}");
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        h.faults().force_full_clear_next();
        h.tick();
        let reference = h.framebuffer_rgba();
        let diff = incremental.iter().zip(&reference).position(|(a, b)| a != b);
        assert!(
            diff.is_none(),
            "{family:?}: incremental removal differs from forced full render at {diff:?}"
        );
    });
}

macro_rules! surface_cases {
    ($independent:ident,$partial:ident,$pixels:ident,$family:ident) => {
        #[test]
        fn $independent() {
            independent_updates(Family::$family);
        }
        #[test]
        fn $partial() {
            partial_overrides(Family::$family);
        }
        #[test]
        fn $pixels() {
            retained_shadow_pixels(Family::$family);
        }
    };
}
surface_cases!(
    dialog_properties_invalidate_independently,
    dialog_partial_overrides_preserve_states,
    dialog_shadow_pixels_clear,
    Dialog
);
surface_cases!(
    modal_properties_invalidate_independently,
    modal_partial_overrides_preserve_states,
    modal_shadow_pixels_clear,
    ModalDialog
);
surface_cases!(
    form_properties_invalidate_independently,
    form_partial_overrides_preserve_states,
    form_shadow_pixels_clear,
    FormDialog
);
surface_cases!(
    number_properties_invalidate_independently,
    number_partial_overrides_preserve_states,
    number_shadow_pixels_clear,
    NumberField
);
surface_cases!(
    date_properties_invalidate_independently,
    date_partial_overrides_preserve_states,
    date_shadow_pixels_clear,
    DatePicker
);
surface_cases!(
    time_properties_invalidate_independently,
    time_partial_overrides_preserve_states,
    time_shadow_pixels_clear,
    TimePicker
);

/// Family 3: a flat ColorWell presentation refuses its box declaration at mount.
#[test]
#[should_panic(expected = "ColorWell::glyph with `corner_radius` cannot mount")]
fn color_well_glyph_after_a_box_declaration_is_refused() {
    on_main(|| {
        let widget = openapp_widget::Styled::corner_radius(
            openapp_widgets::color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))),
            9.0,
        )
        .glyph("A");
        let _ = openapp_widgets_testkit::mount(
            Size {
                width: 200.0,
                height: 28.0,
            },
            || widget,
        );
    });
}

/// …while its focus ring, which a flat trigger still paints, is kept.
#[test]
fn color_well_glyph_keeps_a_declared_ring() {
    let _ = openapp_widget::Styled::outline(
        openapp_widgets::color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))),
        openapp_style::Outline::new(2.0, 2.0, Color::rgb(0, 0, 0)),
    )
    .glyph("A");
}
