//! U4-7a: a real header subtree, a body-only clip and independent toggle semantics.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key, WindowId};
use openapp_signals::Signal;
use openapp_widget::{AxRole, Sizable, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, MountSpec};
use std::{cell::Cell, rc::Rc};
fn install(app: WidgetApp) -> HeadlessHarness<WidgetApp> {
    install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let mut h = MountSpec::new(Size {
        width: 400.0,
        height: 260.0,
    })
    .unpainted()
    .install(app);
    h.tick_until_idle();
    h
}
fn owner(h: &HeadlessHarness<WidgetApp>) -> WidgetId {
    h.app()
        .runtime(WindowId::MAIN)
        .unwrap()
        .find(Query::type_name("DisclosureGroup"))[0]
}
fn named(h: &HeadlessHarness<WidgetApp>, name: &str) -> WidgetId {
    h.find(Query::label(name))
        .unique_ax()
        .expect("the custom header/body widget is mounted and published")
        .widget_id()
        .unwrap()
}
fn center(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> Point {
    let b = h.widget_bounds(id).unwrap();
    Point::new(
        b.origin.x + b.size.width * 0.5,
        b.origin.y + b.size.height * 0.5,
    )
}
fn basic() -> (HeadlessHarness<WidgetApp>, Signal<bool>, Rc<Cell<usize>>) {
    let expanded = Signal::new(true);
    let value = expanded.clone();
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let app = WidgetApp::new_once(move || {
        let reset = button("Reset");
        reset.clicked().listen(move |_| count.set(count.get() + 1));
        WidgetApp::root(
            disclosure_group("Advanced", value)
                .animate(false)
                .header_widget(
                    row()
                        .child(text("Summary").accessibility_label("Summary"))
                        .child(reset),
                )
                .body(
                    column()
                        .child(text("Body content").accessibility_label("Body content"))
                        .child(button("Body action")),
                ),
        )
    });
    (install(app), expanded, clicks)
}
#[test]
fn header_button_owns_input_hover_focus_and_identity_across_collapse() {
    on_main(|| {
        let (mut h, expanded, count) = basic();
        let reset = named(&h, "Reset");
        let point = center(&h, reset);
        h.mouse_move(point);
        h.tick_until_idle();
        let bits = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .arena()
            .pseudo_state_source(reset)
            .unwrap()
            .peek();
        assert_ne!(
            bits & openapp_widget::pseudo::HOVER,
            0,
            "the header Button owns hover"
        );
        h.click_at(point);
        h.tick_until_idle();
        assert_eq!(count.get(), 1);
        assert!(expanded.peek());
        assert_eq!(h.focused_widget(), Some(reset));
        h.press_key(Key::Enter);
        h.press_key(Key::Space);
        h.tick_until_idle();
        assert_eq!(count.get(), 3);
        assert!(expanded.peek());
        let summary = named(&h, "Summary");
        h.click_at(center(&h, summary));
        h.tick_until_idle();
        assert!(!expanded.peek(), "an unhandled header click toggles once");
        assert_eq!(named(&h, "Reset"), reset);
        assert!(h.tab_order().contains(&reset));
        assert!(h.find(Query::label("Body action")).unique_ax().is_none());
        h.click_at(center(&h, summary));
        h.tick_until_idle();
        assert!(expanded.peek());
        assert_eq!(named(&h, "Reset"), reset);
    });
}
#[test]
fn captured_button_drag_out_cancels_without_toggling() {
    on_main(|| {
        let (mut h, expanded, count) = basic();
        let reset = named(&h, "Reset");
        let b = h.widget_bounds(owner(&h)).unwrap();
        h.mouse_down(center(&h, reset));
        h.mouse_up(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
        h.tick_until_idle();
        assert_eq!(count.get(), 0);
        assert!(expanded.peek());
    });
}
#[test]
fn body_press_dragged_into_the_header_does_not_toggle() {
    on_main(|| {
        let (mut h, expanded, _) = basic();
        let body = named(&h, "Body content");
        let b = h.widget_bounds(owner(&h)).unwrap();
        h.mouse_down(center(&h, body));
        h.mouse_up(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
        h.tick_until_idle();
        assert!(
            expanded.peek(),
            "a body-origin release is ineligible even inside the strip"
        );
    });
}
#[test]
fn taller_header_moves_the_body_and_header_only_groups_hug_the_strip() {
    on_main(|| {
        for body in [false, true] {
            let app = WidgetApp::new_once(move || {
                let group = disclosure_group("Tall", Signal::new(true))
                    .animate(false)
                    .header_widget(button("Tall header").font_size(40.0));
                WidgetApp::root(if body {
                    group.body(text("Below").accessibility_label("Below"))
                } else {
                    group
                })
            });
            let h = install(app);
            let group = h.widget_bounds(owner(&h)).unwrap();
            let header = h.widget_bounds(named(&h, "Tall header")).unwrap();
            assert!(
                header.size.height > 33.0,
                "custom content grows above the old 32px strip"
            );
            if body {
                let below = h.widget_bounds(named(&h, "Below")).unwrap();
                assert!(below.origin.y >= group.origin.y + header.size.height - 0.5);
            } else {
                assert!(
                    (group.size.height - header.size.height).abs() < 0.5,
                    "header-only footprint equals the strip"
                );
            }
        }
    });
}
#[test]
fn custom_header_uses_a_container_and_a_separate_expandable_toggle() {
    on_main(|| {
        let (mut h, expanded, _) = basic();
        let group = owner(&h);
        assert_eq!(
            h.find(Query::role(AxRole::Generic, Some("Advanced")))
                .unique_ax()
                .unwrap()
                .widget_id(),
            Some(group)
        );
        let toggle = h
            .find(Query::role(AxRole::Button, Some("Advanced")))
            .unique_ax()
            .expect("dedicated toggle")
            .widget_id()
            .unwrap();
        let reset = named(&h, "Reset");
        assert_ne!(toggle, reset);
        assert_ne!(toggle, group);
        assert!(h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .ax_enqueue_action(
                openapp_platform::AxTarget::Widget(group),
                openapp_platform::AxGesture::Press
            ));
        h.tick_until_idle();
        assert!(
            expanded.peek(),
            "the container has no duplicate toggle action"
        );
        assert!(h.tab_order().contains(&toggle));
        assert!(!h.tab_order().contains(&group));
        let b = h.widget_bounds(toggle).unwrap();
        h.click_at(Point::new(b.origin.x + 8.0, b.origin.y + 8.0));
        h.tick_until_idle();
        assert!(!expanded.peek());
        assert_eq!(h.focused_widget(), Some(toggle));
        h.press_key(Key::Enter);
        h.tick_until_idle();
        assert!(expanded.peek());
        assert_eq!(
            h.find(Query::role(AxRole::Button, Some("Advanced")))
                .unique_ax()
                .unwrap()
                .node
                .state
                .expanded,
            Some(true)
        );
        let mut children = Vec::new();
        h.app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .arena()
            .get(toggle)
            .unwrap()
            .children(&mut children);
        assert!(
            children.is_empty(),
            "the toggle does not contain header buttons"
        );
    });
}
#[test]
fn reactive_multiline_header_grows_and_shrinks_without_remounting() {
    on_main(|| {
        let title = Signal::new("Title".to_owned());
        let text = title.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                disclosure_group("Dynamic", Signal::new(true))
                    .animate(false)
                    .header_widget(openapp_widgets::text(text).accessibility_label("Dynamic title"))
                    .body(openapp_widgets::text("Below").accessibility_label("Below")),
            )
        });
        let mut h = install(app);
        let id = named(&h, "Dynamic title");
        let first = h.widget_bounds(named(&h, "Below")).unwrap().origin.y;
        title.set("one\ntwo\nthree\nfour".into());
        h.tick_until_idle();
        assert_eq!(named(&h, "Dynamic title"), id);
        let tall = h.widget_bounds(named(&h, "Below")).unwrap().origin.y;
        assert!(tall > first + 20.0);
        title.set("Title".into());
        h.tick_until_idle();
        assert_eq!(named(&h, "Dynamic title"), id);
        assert!((h.widget_bounds(named(&h, "Below")).unwrap().origin.y - first).abs() < 0.5);
    });
}

#[test]
fn body_keeps_natural_height_while_the_host_band_animates() {
    on_main(|| {
        let expanded = Signal::new(false);
        let state = expanded.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                disclosure_group("Animated", state)
                    .header_widget(button("Animated header"))
                    .body(
                        column()
                            .child(text("Body line"))
                            .child(button("Body action")),
                    ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 400.0,
            height: 260.0,
        })
        .unpainted()
        .install(app);
        h.tick();
        h.advance(std::time::Duration::from_millis(300));
        h.tick_until_idle();
        expanded.set(true);
        h.tick();
        h.advance(std::time::Duration::from_millis(300));
        h.tick_until_idle();
        let group = owner(&h);
        let rt = h.app().runtime(WindowId::MAIN).unwrap();
        let arena = rt.arena();
        let w = arena.get(group).unwrap();
        let body = w.natural_measure_body().unwrap();
        let g = (w as &dyn std::any::Any)
            .downcast_ref::<DisclosureGroup>()
            .unwrap();
        let natural = g.__measured_body_height_for_test();
        assert!(natural > 0.0);
        g.__set_animation_progress_for_test(0.5);
        drop(arena);
        h.tick();
        let body = h.widget_bounds(body).unwrap();
        assert!(
            (body.size.height - natural).abs() < 0.5,
            "the content retains its natural height"
        );
        let host = h
            .app()
            .runtime(WindowId::MAIN)
            .unwrap()
            .find(Query::type_name("DisclosureBodyHost"))
            .into_iter()
            .next()
            .expect("a separate animated clip host");
        let band = h.widget_bounds(host).unwrap();
        assert!(
            band.size.height > 0.0 && band.size.height < natural - 0.5,
            "the band shrinks without reflowing the content: {band:?}, {body:?}"
        );
    });
}
#[test]
fn fixed_height_header_content_grows_the_strip() {
    on_main(|| {
        let app = WidgetApp::new_once(|| {
            WidgetApp::root(
                disclosure_group("Fixed", Signal::new(true))
                    .animate(false)
                    .header_widget(button("Fixed header").height(80.0))
                    .body(text("Below").accessibility_label("Below")),
            )
        });
        let h = install(app);
        let group = h.widget_bounds(owner(&h)).unwrap();
        let header = h.widget_bounds(named(&h, "Fixed header")).unwrap();
        assert!(
            header.size.height >= 79.5,
            "a declared child height is part of measurement"
        );
        assert!(h.widget_bounds(named(&h, "Below")).unwrap().origin.y >= group.origin.y + 79.5);
    });
}
#[test]
fn toggle_ax_republishes_for_external_expansion_and_native_press() {
    on_main(|| {
        let expanded = Signal::new(true);
        let state = expanded.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                disclosure_group("AX group", state)
                    .animate(false)
                    .header_widget(button("AX child"))
                    .body(text("Below")),
            )
        });
        let mut h =
            install(app).with_ax_demand(openapp_platform::app::HeadlessAxDemand::Incremental);
        h.tick_until_idle();
        let toggle = h
            .find(Query::role(AxRole::Button, Some("AX group")))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let count = h.ax_publish_count();
        expanded.set(false);
        h.tick_until_idle();
        assert!(h.ax_publish_count() > count);
        assert_eq!(
            h.find(Query::role(AxRole::Button, Some("AX group")))
                .unique_ax()
                .unwrap()
                .node
                .state
                .expanded,
            Some(false)
        );
        assert!(h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .ax_enqueue_action(
                openapp_platform::AxTarget::Widget(toggle),
                openapp_platform::AxGesture::Focus
            ));
        h.tick_until_idle();
        assert_eq!(h.focused_widget(), Some(toggle));
        assert!(h
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .ax_enqueue_action(
                openapp_platform::AxTarget::Widget(toggle),
                openapp_platform::AxGesture::Press
            ));
        h.tick_until_idle();
        assert!(expanded.peek());
    });
}
type ProbeChannels = Rc<Cell<Option<(openapp_paint::Color, openapp_paint::Color)>>>;
struct ScopedProbe {
    name: &'static str,
    channels: ProbeChannels,
}
impl openapp_widget::Renderable for ScopedProbe {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.channels.set(Some((
            ctx.theme.ink(ctx.app_theme()),
            ctx.app_theme().surface,
        )));
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(ctx.app_theme().surface),
        );
    }
}
impl openapp_widget::Widget for ScopedProbe {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(120.0),
                height: input.height.unwrap_or(40.0),
            })
        }))
    }
    fn type_name(&self) -> &'static str {
        self.name
    }
}
fn crop(
    frame: &openapp_platform::headless::Frame,
    b: openapp_geo::Rect,
    w: usize,
    h: usize,
) -> Vec<u8> {
    let (mut out, x, y) = (
        Vec::new(),
        b.origin.x.round() as usize,
        b.origin.y.round() as usize,
    );
    for row in y..y + h {
        let start = (row * frame.width() as usize + x) * 4;
        out.extend_from_slice(&frame.rgba()[start..start + w * 4]);
    }
    out
}
#[test]
fn scoped_header_matches_the_same_mounted_body_content_in_light_dark_and_rtl() {
    on_main(|| {
        for theme in [openapp_style::Theme::light(), openapp_style::Theme::dark()] {
            for direction in [
                openapp_geo::LayoutDirection::Ltr,
                openapp_geo::LayoutDirection::Rtl,
            ] {
                let head = Rc::new(Cell::new(None));
                let body = Rc::new(Cell::new(None));
                let (a, b) = (head.clone(), body.clone());
                let spec = openapp_style::ThemeSpec::from(openapp_style::Theme::light())
                    .with_surface(openapp_paint::Color::rgb(29, 47, 83))
                    .with_on_background(openapp_paint::Color::rgb(231, 219, 197));
                let app = WidgetApp::new_once(move || {
                    WidgetApp::root(
                        disclosure_group("Scoped", Signal::new(true))
                            .animate(false)
                            .header_widget(with_theme(
                                spec.clone(),
                                ScopedProbe {
                                    name: "HeaderProbe",
                                    channels: a,
                                },
                            ))
                            .body(with_theme(
                                spec,
                                ScopedProbe {
                                    name: "BodyProbe",
                                    channels: b,
                                },
                            )),
                    )
                })
                .theme(Signal::new(theme.clone()));
                let mut h = install(app);
                h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                h.tick_until_idle();
                let rt = h.app().runtime(WindowId::MAIN).unwrap();
                let ha = rt.find(Query::type_name("HeaderProbe"))[0];
                let ba = rt.find(Query::type_name("BodyProbe"))[0];
                let (hb, bb) = (h.widget_bounds(ha).unwrap(), h.widget_bounds(ba).unwrap());
                assert_eq!(head.get(), body.get());
                let frame = h.snapshot();
                let width = hb.size.width.min(bb.size.width).floor() as usize;
                let height = hb.size.height.min(bb.size.height).floor() as usize;
                assert!(width > 0 && height > 0);
                assert_eq!(
                    crop(&frame, hb, width, height),
                    crop(&frame, bb, width, height),
                    "exact scoped pixels under {direction:?}"
                );
            }
        }
    });
}
struct OverflowBody;
impl openapp_widget::Renderable for OverflowBody {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            openapp_geo::space::Rect::new(
                b.origin.x,
                b.origin.y - 120.0,
                b.size.width,
                b.size.height + 240.0,
            ),
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgb(3, 239, 17)),
        );
    }
}
impl openapp_widget::Widget for OverflowBody {
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform(openapp_widget::MappingValue::computed(|_| {
            openapp_geo::Affine::translate(0.0, -120.0)
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(200.0),
                height: 120.0,
            })
        }))
    }
}
#[test]
fn body_overflow_cannot_paint_into_the_header() {
    on_main(|| {
        let expanded = Signal::new(true);
        let state = expanded.clone();
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                disclosure_group("Clip", state)
                    .animate(false)
                    .header_widget(button("Protected header"))
                    .body(OverflowBody),
            )
        });
        let mut h = install(app);
        let header = named(&h, "Protected header");
        let bounds = h.widget_bounds(header).unwrap();
        assert_eq!(
            h.hit_chain(center(&h, header))[0].widget,
            header,
            "the transformed body cannot intercept a header hit outside its host clip"
        );
        let open = h.snapshot();
        expanded.set(false);
        h.tick_until_idle();
        let closed = h.snapshot();
        assert_eq!(
            crop(
                &open,
                bounds,
                bounds.size.width.floor() as usize,
                bounds.size.height.floor() as usize
            ),
            crop(
                &closed,
                bounds,
                bounds.size.width.floor() as usize,
                bounds.size.height.floor() as usize
            ),
            "body ink is confined below the actual strip"
        );
    });
}

#[test]
fn disabled_header_button_ignores_activation_and_the_group_toggles_once() {
    on_main(|| {
        let expanded = Signal::new(true);
        let state = expanded.clone();
        let count = Rc::new(Cell::new(0));
        let clicks = count.clone();
        let app = WidgetApp::new_once(move || {
            let child = button("Disabled header").disabled(true);
            child
                .clicked()
                .listen(move |_| clicks.set(clicks.get() + 1));
            WidgetApp::root(
                disclosure_group("Disabled child group", state)
                    .animate(false)
                    .header_widget(child)
                    .body(text("Below")),
            )
        });
        let mut h = install(app);
        let id = named(&h, "Disabled header");
        h.click_at(center(&h, id));
        h.tick_until_idle();
        assert_eq!(count.get(), 0);
        assert!(
            !expanded.peek(),
            "the ignored disabled release bubbles to the enabled group"
        );
        h.click_at(center(&h, id));
        h.tick_until_idle();
        assert_eq!(count.get(), 0);
        assert!(expanded.peek(), "each release toggles exactly once");
    });
}

#[test]
fn narrow_wrapped_header_tracks_its_allocated_width_and_reserves_the_chevron() {
    on_main(|| {
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            let app = WidgetApp::new_once(|| {
                WidgetApp::root(disclosure_group("Wrapped",Signal::new(true)).animate(false).chevron_position(ChevronPosition::Trailing)
            .header_widget(text("A long custom header that wraps across several lines when its width becomes narrow").accessibility_label("Wrapped title"))
            .body(text("Below").accessibility_label("Below")))
            });
            let mut h = install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, direction);
            h.tick_until_idle();
            let id = named(&h, "Wrapped title");
            let wide = h.widget_bounds(id).unwrap();
            h.resize(Size {
                width: 140.0,
                height: 260.0,
            });
            h.tick_until_idle();
            let narrow = h.widget_bounds(id).unwrap();
            let group = h.widget_bounds(owner(&h)).unwrap();
            assert!(
                narrow.size.height > wide.size.height + 10.0,
                "wrapping grows the strip at the actual available width"
            );
            assert!(
                narrow.size.width < group.size.width - 16.0,
                "the trailing glyph and insets are reserved"
            );
            if direction == openapp_geo::LayoutDirection::Ltr {
                assert!(
                    narrow.origin.x + narrow.size.width < group.origin.x + group.size.width - 16.0
                );
            } else {
                assert!(narrow.origin.x > group.origin.x + 16.0);
            }
            assert!(
                h.widget_bounds(named(&h, "Below")).unwrap().origin.y
                    >= narrow.origin.y + narrow.size.height - 0.5
            );
            h.resize(Size {
                width: 400.0,
                height: 260.0,
            });
            h.tick_until_idle();
            assert_eq!(named(&h, "Wrapped title"), id);
            assert!((h.widget_bounds(id).unwrap().size.height - wide.size.height).abs() < 0.5);
        }
    });
}
struct HeaderTransform {
    content: openapp_widget::ChildSlot,
}
impl openapp_widget::Renderable for HeaderTransform {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for HeaderTransform {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.content.id());
    }
    fn register_children(&mut self, arena: &mut openapp_widget::WidgetArena) {
        self.content.realize(arena);
    }
    fn forget_child(&mut self, id: WidgetId) {
        self.content.forget(id);
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform(openapp_widget::MappingValue::computed(|_| {
            openapp_geo::Affine::translate(17.0, 13.0)
        }))
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::fill())
    }
}
#[test]
fn scrolling_and_transformed_ancestors_preserve_header_hit_coordinates() {
    on_main(|| {
        for transformed in [false, true] {
            let controller = ScrollController::new();
            let scroll = controller.clone();
            let expanded = Signal::new(true);
            let state = expanded.clone();
            let count = Rc::new(Cell::new(0));
            let clicks = count.clone();
            let app = WidgetApp::new_once(move || {
                let child = button("Scrolled header");
                child
                    .clicked()
                    .listen(move |_| clicks.set(clicks.get() + 1));
                let content = scroll_area(
                    column()
                        .child(spacer_of(100.0))
                        .child(
                            disclosure_group("Scrolled", state)
                                .animate(false)
                                .header_widget(child)
                                .body(text("Below")),
                        )
                        .child(spacer_of(400.0)),
                )
                .with_controller(scroll);
                if transformed {
                    WidgetApp::root(HeaderTransform {
                        content: openapp_widget::ChildSlot::new(content),
                    })
                } else {
                    WidgetApp::root(content)
                }
            });
            let mut h = install(app);
            let id = named(&h, "Scrolled header");
            let before = h.widget_bounds(id).unwrap();
            controller.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 70.0),
            );
            h.tick_until_idle();
            assert!(
                (controller.offset_signal().peek().y - 70.0).abs() < 0.5,
                "the scenario actually scrolls"
            );
            let after = h.widget_bounds(id).unwrap();
            assert!((before.origin.y - after.origin.y - 70.0).abs() < 0.5);
            let point = center(&h, id);
            assert_eq!(h.hit_chain(point)[0].widget, id);
            h.click_at(point);
            h.tick_until_idle();
            assert_eq!(count.get(), 1);
            assert!(expanded.peek());
            let toggle = h
                .find(Query::role(AxRole::Button, Some("Scrolled")))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let b = h.widget_bounds(toggle).unwrap();
            h.click_at(Point::new(b.origin.x + 4.0, b.origin.y + 4.0));
            h.tick_until_idle();
            assert!(!expanded.peek());
        }
    });
}
#[test]
fn mounted_header_state_frames_repeat_exactly() {
    on_main(|| {
        let root = std::env::var_os("OPENAPP_REFERENCE_OUTPUT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                    .parent()
                    .unwrap()
                    .join("style-axes-evidence/u4-7a/header-frames")
            });
        let mut manifest = Vec::new();
        for repeat in ["G1", "G2"] {
            for (mode, theme) in [
                ("light", openapp_style::Theme::light()),
                ("dark", openapp_style::Theme::dark()),
            ] {
                for direction in [
                    openapp_geo::LayoutDirection::Ltr,
                    openapp_geo::LayoutDirection::Rtl,
                ] {
                    let expanded = Signal::new(true);
                    let state = expanded.clone();
                    let app = WidgetApp::new_once(move || {
                        WidgetApp::root(
                            disclosure_group("Advanced", state)
                                .animate(false)
                                .chevron_position(ChevronPosition::Trailing)
                                .header_widget(
                                    row().child(text("Custom header")).child(button("Reset")),
                                )
                                .body(
                                    column()
                                        .child(text("Body content"))
                                        .child(button("Body action")),
                                ),
                        )
                    })
                    .theme(Signal::new(theme.clone()));
                    let mut h = install(app);
                    h.app_mut().set_layout_direction(WindowId::MAIN, direction);
                    h.tick_until_idle();
                    let reset = named(&h, "Reset");
                    let point = center(&h, reset);
                    let mut frames = Vec::new();
                    for state in [
                        "expanded",
                        "collapsed",
                        "hover",
                        "focus",
                        "press",
                        "toggle-focus",
                        "toggle-press",
                    ] {
                        match state {
                            "collapsed" => {
                                expanded.set(false);
                                h.tick_until_idle();
                            }
                            "hover" => {
                                h.mouse_move(point);
                                h.tick_until_idle();
                            }
                            "focus" => {
                                assert!(h.ax_focus("Reset"));
                                h.tick_until_idle();
                            }
                            "press" => {
                                h.mouse_down(point);
                                h.tick_until_idle();
                            }
                            "toggle-focus" => {
                                h.mouse_up(point);
                                let toggle = h
                                    .find(Query::role(AxRole::Button, Some("Advanced")))
                                    .unique_ax()
                                    .unwrap()
                                    .widget_id()
                                    .unwrap();
                                h.press_key(Key::Tab);
                                h.tick_until_idle();
                                assert_eq!(h.focused_widget(), Some(toggle));
                            }
                            "toggle-press" => {
                                let b = h.widget_bounds(owner(&h)).unwrap();
                                h.mouse_down(Point::new(
                                    b.origin.x + b.size.width - 4.0,
                                    b.origin.y + 4.0,
                                ));
                                h.tick_until_idle();
                            }
                            _ => {}
                        }
                        let path = root
                            .join(repeat)
                            .join(mode)
                            .join(format!("{direction:?}"))
                            .join(state);
                        let dump =
                            openapp_widgets_testkit::dump::dump_with_traces(&mut h, &path, None)
                                .unwrap();
                        manifest.push(serde_json::json!({"repeat":repeat,"mode":mode,"direction":format!("{direction:?}"),"state":state,"frame":dump.hashes["frame.png"]}));
                        frames.push(h.snapshot());
                    }
                    let mut pixels = Vec::new();
                    for y in 0..260usize {
                        for frame in &frames {
                            pixels.extend_from_slice(&frame.rgba()[y * 400 * 4..(y + 1) * 400 * 4]);
                        }
                    }
                    openapp_paint::test_support::golden::write_png(
                        &root.join(repeat).join(format!("{mode}-{direction:?}.png")),
                        2800,
                        260,
                        &pixels,
                    )
                    .unwrap();
                }
            }
        }
        for mode in ["light", "dark"] {
            for direction in ["Ltr", "Rtl"] {
                for state in [
                    "expanded",
                    "collapsed",
                    "hover",
                    "focus",
                    "press",
                    "toggle-focus",
                    "toggle-press",
                ] {
                    let a = manifest
                        .iter()
                        .find(|r| {
                            r["repeat"] == "G1"
                                && r["mode"] == mode
                                && r["direction"] == direction
                                && r["state"] == state
                        })
                        .unwrap();
                    let b = manifest
                        .iter()
                        .find(|r| {
                            r["repeat"] == "G2"
                                && r["mode"] == mode
                                && r["direction"] == direction
                                && r["state"] == state
                        })
                        .unwrap();
                    assert_eq!(a["frame"], b["frame"]);
                }
            }
        }
        std::fs::write(
            root.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
        println!("HEADER_FRAME_ROOT {}", root.display());
    });
}

#[test]
fn hugging_custom_header_includes_child_preference_and_reserved_chrome() {
    on_main(|| {
        for position in [ChevronPosition::Leading, ChevronPosition::Trailing] {
            let app = WidgetApp::new_once(move || {
                WidgetApp::root(
                    column().align(openapp_layout::AlignItems::Start).child(
                        disclosure_group("X", Signal::new(false))
                            .animate(false)
                            .chevron_position(position)
                            .header_widget(button("A wide custom caption")),
                    ),
                )
            });
            let h = install(app);
            let group = h.widget_bounds(owner(&h)).unwrap();
            let child = h.widget_bounds(named(&h, "A wide custom caption")).unwrap();
            assert!(
                group.size.width > 200.0 && group.size.width < 400.0,
                "the child sets a hugging preferred width: {group:?}"
            );
            assert!(
                group.size.width - child.size.width >= 31.5,
                "the chevron, spacing and edge insets add to child preference"
            );
        }
    });
}
#[test]
fn bare_layout_updates_the_body_host_clip_and_header_hit_before_paint() {
    on_main(|| {
        let font = Signal::new(14.0);
        let expanded = Signal::new(true);
        let mut rt = openapp_widget::Runtime::new(WindowId::MAIN);
        let root = rt.scope_run(|| {
            column().child(
                disclosure_group("Header", expanded.clone())
                    .animate(false)
                    .font_size(font.clone())
                    .body(text("Body").font_size(14.0)),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(root);
        let size = Size {
            width: 400.0,
            height: 260.0,
        };
        for _ in 0..3 {
            rt.tick(
                &[],
                size,
                &mut openapp_paint::test_support::MockPainter::new(),
            );
        }
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        let group = ids[0];
        ids.clear();
        rt.arena().get(group).unwrap().children(&mut ids);
        let host = ids[0];
        assert_eq!(
            rt.arena().get(host).unwrap().type_name(),
            "DisclosureBodyHost"
        );
        let mapping = rt.arena().get(host).unwrap().mapping();
        let before = rt.bounds_for_test_support().get(host).unwrap();
        font.set(48.0);
        openapp_signals::SignalRuntime::flush();
        rt.layout(size);
        rt.layout(size);
        let group_rect = rt.bounds_for_test_support().get(group).unwrap();
        let after = rt.bounds_for_test_support().get(host).unwrap();
        assert!(after.origin.y > before.origin.y + 20.0);
        assert_eq!(
            mapping
                .resolve(openapp_geo::LayoutDirection::Ltr, after)
                .clip
                .unwrap()
                .band,
            after,
            "the committed band is the actual clip before any paint"
        );
        assert!(rt
            .arena()
            .get(group)
            .unwrap()
            .mapping()
            .resolve(openapp_geo::LayoutDirection::Ltr, group_rect)
            .clip
            .is_none());
        let point = Point::new(
            group_rect.origin.x + 8.0,
            (before.origin.y + after.origin.y) * 0.5,
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            !expanded.peek(),
            "the enlarged header is clickable without caller preparation or paint"
        );
    });
}
