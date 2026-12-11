//! Mounted baseline/candidate frames with explicit control, size and input arms.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_platform::{headless::HeadlessHarness, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{pseudo, Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{dial, range_slider, slider, Dial, RangeHandle, RangeSlider};

#[derive(Clone, Copy, Debug)]
enum Control {
    Slider,
    Range,
    Dial,
}
impl Control {
    fn build(self, disabled: bool) -> Box<dyn Widget> {
        match self {
            Self::Slider => Box::new(
                slider(Signal::new(0.35))
                    .disabled(disabled)
                    .accessibility_label("range capture"),
            ),
            Self::Range => Box::new(
                range_slider(Signal::new((0.25, 0.75)))
                    .disabled(disabled)
                    .accessibility_label("range capture"),
            ),
            Self::Dial => Box::new(
                dial(Signal::new(0.5))
                    .disabled(disabled)
                    .accessibility_label("range capture"),
            ),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Arm {
    Rest,
    HoverLower,
    HoverUpper,
    ActiveLower,
    ActiveUpper,
    FocusLower,
    FocusUpper,
    Disabled,
}

#[test]
fn range_surface_frames_have_live_input_arms_and_repeatable_pixels() {
    on_main(|| {
        for dark in [false, true] {
            for control in [Control::Slider, Control::Range, Control::Dial] {
                for height in [90.0_f32, 12.0] {
                    let mut lower_focus = None;
                    for arm in [
                        Arm::Rest,
                        Arm::HoverLower,
                        Arm::HoverUpper,
                        Arm::ActiveLower,
                        Arm::ActiveUpper,
                        Arm::FocusLower,
                        Arm::FocusUpper,
                        Arm::Disabled,
                    ] {
                        if !matches!(control, Control::Range)
                            && matches!(arm, Arm::HoverUpper | Arm::ActiveUpper | Arm::FocusUpper)
                        {
                            continue;
                        }
                        let theme = Signal::new(if dark { Theme::dark() } else { Theme::light() });
                        let app = WidgetApp::new(move || {
                            WidgetApp::root(control.build(arm == Arm::Disabled))
                        })
                        .theme(theme);
                        let mut h = {
                            let __w606_mount_app = app;
                            let __w606_mount_size = Size {
                                width: 260.0,
                                height,
                            };
                            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                                .unpainted()
                                .install(__w606_mount_app)
                        };
                        {
                            let __w606_frame_count: u64 = 3;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let hit = h
                            .find(openapp_platform::query::Query::label("range capture"))
                            .unique_ax()
                            .expect("the actual control is mounted");
                        let id = hit.widget_id().unwrap();
                        let bounds = hit.bounds.unwrap();
                        let upper =
                            matches!(arm, Arm::HoverUpper | Arm::ActiveUpper | Arm::FocusUpper);
                        let point = match control {
                            Control::Dial => {
                                let local = h
                                    .app()
                                    .runtime(WindowId::MAIN)
                                    .unwrap()
                                    .widget::<Dial>(id)
                                    .unwrap()
                                    .indicator_center_for_test(0.5);
                                Point::new(bounds.origin.x + local.x, bounds.origin.y + local.y)
                            }
                            Control::Slider | Control::Range => {
                                let radius = 8.0_f32
                                    .min(bounds.size.height * 0.5)
                                    .min(bounds.size.width * 0.5);
                                let fraction = if matches!(control, Control::Slider) {
                                    0.35
                                } else if upper {
                                    0.75
                                } else {
                                    0.25
                                };
                                Point::new(
                                    bounds.origin.x
                                        + radius
                                        + (bounds.size.width - 2.0 * radius) * fraction,
                                    bounds.origin.y + bounds.size.height * 0.5,
                                )
                            }
                        };
                        match arm {
                            Arm::HoverLower | Arm::HoverUpper => {
                                h.mouse_move(point);
                            }
                            Arm::ActiveLower | Arm::ActiveUpper => {
                                h.mouse_move(point);
                                h.mouse_down(point);
                            }
                            Arm::FocusLower | Arm::FocusUpper => {
                                {
                                    let __w606_input_0 = &mut h;
                                    let __w606_input_1 = Key::Tab;
                                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                    let key: Key = __w606_input_1;
                                    h.dispatch_event(
                                        &openapp_platform::input_recipe::KeyDown {
                                            key,
                                            modifiers: Modifiers::NONE,
                                            repeat: false,
                                        }
                                        .build(),
                                    );
                                };
                                assert_eq!(
                                    h.focused_widget(),
                                    Some(id),
                                    "focus reaches the labelled control"
                                );
                                if upper {
                                    {
                                        let __w606_input_0 = &mut h;
                                        let __w606_input_1 = Key::ArrowUp;
                                        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                                        let key: Key = __w606_input_1;
                                        h.dispatch_event(
                                            &openapp_platform::input_recipe::KeyDown {
                                                key,
                                                modifiers: Modifiers::NONE,
                                                repeat: false,
                                            }
                                            .build(),
                                        );
                                    };
                                }
                            }
                            _ => {}
                        }
                        {
                            let __w606_frame_count: u64 = 3;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let bits = h
                            .app()
                            .runtime(WindowId::MAIN)
                            .unwrap()
                            .arena()
                            .pseudo_state_bits(id);
                        let required = match arm {
                            Arm::HoverLower | Arm::HoverUpper => pseudo::HOVER,
                            Arm::ActiveLower | Arm::ActiveUpper => pseudo::ACTIVE,
                            Arm::FocusLower | Arm::FocusUpper => pseudo::FOCUS,
                            Arm::Disabled => pseudo::DISABLED,
                            Arm::Rest => 0,
                        };
                        assert_eq!(
                            bits & required,
                            required,
                            "{control:?} {arm:?} must be live"
                        );
                        if matches!(control, Control::Range) {
                            let range = h
                                .app()
                                .runtime(WindowId::MAIN)
                                .unwrap()
                                .widget::<RangeSlider>(id)
                                .unwrap();
                            let handle = if upper {
                                RangeHandle::Upper
                            } else {
                                RangeHandle::Lower
                            };
                            match arm {
                                Arm::HoverLower | Arm::HoverUpper => {
                                    assert_eq!(range.hovered_handle(), Some(handle))
                                }
                                Arm::ActiveLower | Arm::ActiveUpper => {
                                    assert_eq!(range.active_handle(), Some(handle))
                                }
                                Arm::FocusLower | Arm::FocusUpper => {
                                    assert_eq!(range.focused_handle(), handle)
                                }
                                Arm::Rest | Arm::Disabled => {
                                    assert_eq!(range.active_handle(), None)
                                }
                            }
                        }
                        let frame = h.framebuffer_rgba();
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        assert_eq!(
                            frame,
                            h.framebuffer_rgba(),
                            "stable {control:?} {arm:?} pixels"
                        );
                        if arm == Arm::FocusLower {
                            lower_focus = Some(frame.clone());
                        }
                        if arm == Arm::FocusUpper {
                            assert_ne!(
                                lower_focus.as_ref().unwrap(),
                                &frame,
                                "ArrowUp changes the focused handle's real ring"
                            );
                        }
                        let name = format!(
                            "{control:?}-{}-{height}-{arm:?}.png",
                            if dark { "dark" } else { "light" }
                        );
                        openapp_widgets_testkit::dump(
                            &mut h,
                            &format!("family-2/{}", name.trim_end_matches(".png")),
                        )
                        .expect("scenario dump");
                    }
                }
            }
        }
    });
}

/// A pointer moving between handles must repaint although the widget's HOVER
/// bit remains set; the unengaged handle retains its base fill.
#[test]
fn range_hover_tracks_one_handle_without_requiring_a_widget_state_edge() {
    use openapp_paint::Color;
    use openapp_style::{Style, Styleable};
    on_main(|| {
        let base = Color::rgb(17, 83, 139);
        let hover = Color::rgb(237, 31, 107);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                range_slider(Signal::new((0.25, 0.75)))
                    .style(Style::default().with_background(base))
                    .hover_style(
                        Style::default()
                            .with_background(hover)
                            .with_wash(Color::rgba(0, 0, 0, 0)),
                    )
                    .accessibility_label("two handles"),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 260.0,
                height: 90.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let id = h
            .find(openapp_platform::query::Query::label("two handles"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let points = [Point::new(69.0, 45.0), Point::new(191.0, 45.0)];
        let pixel = |frame: &[u8], p: Point| {
            let i = ((p.y as usize) * 260 + p.x as usize) * 4;
            frame[i..i + 3].to_vec()
        };
        for (index, handle) in [(0, RangeHandle::Lower), (1, RangeHandle::Upper)] {
            h.mouse_move(points[index]);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let range = h
                .app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .widget::<RangeSlider>(id)
                .unwrap();
            assert_eq!(range.hovered_handle(), Some(handle));
            drop(range);
            let frame = h.framebuffer_rgba();
            assert_eq!(pixel(&frame, points[index]), vec![237, 31, 107]);
            assert_eq!(pixel(&frame, points[1 - index]), vec![17, 83, 139]);
        }
    });
}

#[test]
fn range_primary_parts_override_shared_fill_and_remain_reactive() {
    use openapp_paint::{Color, Paint};
    use openapp_widget::{DiscStyle, Styled, SurfaceStyle};
    on_main(|| {
        for control in [Control::Slider, Control::Range, Control::Dial] {
            let part = Signal::new(Paint::Solid(Color::rgb(241, 12, 169)));
            let source = part.clone();
            let app = WidgetApp::new(move || {
                let part = SurfaceStyle::new().background(source.clone());
                let w: Box<dyn Widget> = match control {
                    // The slider's thumb is a disc (api-h3: `DiscStyle`); the
                    // range thumbs and the dial indicator stay surfaces.
                    Control::Slider => Box::new(
                        slider(Signal::new(0.35))
                            .background(Color::rgb(1, 2, 3))
                            .thumb_style(DiscStyle::new().background(source.clone())),
                    ),
                    Control::Range => Box::new(
                        range_slider(Signal::new((0.25, 0.75)))
                            .background(Color::rgb(1, 2, 3))
                            .thumb_style(part),
                    ),
                    Control::Dial => Box::new(
                        dial(Signal::new(0.35))
                            .background(Color::rgb(1, 2, 3))
                            .indicator_style(part),
                    ),
                };
                WidgetApp::root(w)
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 260.0,
                    height: 90.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let first = h.framebuffer_rgba();
            assert!(
                first.chunks_exact(4).any(|p| p[..3] == [241, 12, 169]),
                "{control:?}: part fill wins"
            );
            part.set(Paint::Solid(Color::rgb(9, 231, 103)));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let second = h.framebuffer_rgba();
            assert!(
                second.chunks_exact(4).any(|p| p[..3] == [9, 231, 103]),
                "{control:?}: new part fill paints"
            );
            assert!(
                !second.chunks_exact(4).any(|p| p[..3] == [241, 12, 169]),
                "{control:?}: old part fill is erased"
            );
            assert_ne!(first, second);
        }
    });
}

#[test]
fn range_shadow_updates_repaint_without_layout_and_erase_previous_ink() {
    use openapp_paint::{Color, Shadow};
    use openapp_widget::Styled;
    on_main(|| {
        for control in [Control::Slider, Control::Range, Control::Dial] {
            let shadow = Signal::new(
                Shadow::new(Point::new(0.0, 18.0), 0.0, Color::rgb(193, 17, 119)).with_spread(4.0),
            );
            let source = shadow.clone();
            let app = WidgetApp::new(move || {
                let w: Box<dyn Widget> = match control {
                    Control::Slider => Box::new(
                        slider(Signal::new(0.35))
                            .shadow(source.clone())
                            .accessibility_label("shadow owner"),
                    ),
                    Control::Range => Box::new(
                        range_slider(Signal::new((0.25, 0.75)))
                            .shadow(source.clone())
                            .accessibility_label("shadow owner"),
                    ),
                    Control::Dial => Box::new(
                        dial(Signal::new(0.35))
                            .shadow(source.clone())
                            .accessibility_label("shadow owner"),
                    ),
                };
                WidgetApp::root(w)
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 260.0,
                    height: 90.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let id = h
                .find(openapp_platform::query::Query::label("shadow owner"))
                .unique_ax()
                .unwrap()
                .widget_id()
                .unwrap();
            let old = h.framebuffer_rgba();
            assert!(
                old.chunks_exact(4).any(|p| p[..3] == [193, 17, 119]),
                "{control:?}: shadow actually paints"
            );
            shadow.set(Shadow::NONE);
            {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                rt.flush_signals();
                let bits = rt.arena().dirty_bits_for(id).unwrap();
                assert!(bits.paint_dirty(), "{control:?}: shadow write repaints");
                assert!(
                    !bits.layout_dirty(),
                    "{control:?}: shadow write never remeasures"
                );
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let incremental = h.framebuffer_rgba();
            assert!(
                !incremental
                    .chunks_exact(4)
                    .any(|p| p[..3] == [193, 17, 119]),
                "{control:?}: previous shadow erased"
            );
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .unwrap()
                .mark_root_paint_dirty_window_scoped();
            h.faults().force_full_clear_next();
            h.tick();
            assert_eq!(
                incremental,
                h.framebuffer_rgba(),
                "{control:?}: incremental erase equals full repaint"
            );
        }
    });
}

#[test]
fn range_overlapping_ink_is_dimmed_once_for_base_and_disabled_opacity() {
    use openapp_style::{Style, Styleable};
    use openapp_widget::Styled;
    on_main(|| {
        for disabled in [false, true] {
            let app = WidgetApp::new(move || {
                let w = range_slider(Signal::new((0.25, 0.75)));
                let w = if disabled {
                    w.disabled(true)
                        .disabled_style(Style::default().with_opacity(0.4))
                } else {
                    w.opacity(0.4)
                };
                WidgetApp::root(w.accessibility_label("opacity overlap"))
            });
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 260.0,
                    height: 90.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let b = h
                .find(openapp_platform::query::Query::label("opacity overlap"))
                .unique_ax()
                .unwrap()
                .bounds
                .unwrap();
            assert_eq!(
                b.size,
                Size {
                    width: 260.0,
                    height: 90.0
                }
            );
            let frame = h.framebuffer_rgba();
            let pixel = |x: usize, y: usize| &frame[(y * 260 + x) * 4..(y * 260 + x) * 4 + 4];
            // Both probes are fully inside the same opaque primary thumb.
            // Only the center also has the opaque between-fill behind it.
            assert_eq!(
                pixel(71, 45),
                pixel(71, 40),
                "disabled={disabled}: overlapping track/handle ink must receive one dim layer"
            );
        }
    });
}
