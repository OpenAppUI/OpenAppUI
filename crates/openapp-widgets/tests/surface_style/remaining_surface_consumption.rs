//! End-to-end reach and independently reactive inputs for the remaining parts.
//! Written before the APIs: missing-method compile failures are the first gate;
//! after storage exists these must fail at actual paint/invalidation consumers.
#![forbid(unsafe_code)]
use openapp_geo::Size;
use openapp_paint::test_support::mock::PaintCall;
use openapp_paint::{Color, Paint, Shadow};
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Border, BorderStyle};
use openapp_widget::{InkSurfaceStyle, OverlayOrigin, SurfaceStyle, Widget, WidgetApp};
#[path = "../support/mounted_app.rs"]
mod mounted_app;
use crate::surface_recorder::{self, Recorder};
use mounted_app::MountedApp;
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, test_box};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
enum Part {
    Stepper,
    Overflow,
    Combo,
    Dropdown,
    Toast,
    Tooltip,
    FindPanel,
    FindSearch,
    FindReplace,
    FindButtons,
    Calendar,
    DateCalendar,
}

fn mount(part: Part, style: SurfaceStyle) -> MountedApp {
    openapp_text::install_default_text_model_registry_factory();

    let body_style = style.clone();
    let detached_style = style.clone();
    let app = WidgetApp::new_once(move || {
        let widget: Box<dyn Widget> = match part {
            Part::Toast => Box::new(test_box(800.0, 400.0)),
            Part::Tooltip => Box::new(button("target").tooltip("bubble")),
            Part::FindPanel | Part::FindSearch | Part::FindReplace | Part::FindButtons => {
                Box::new(text_field_bound(Signal::new(String::from("haystack"))).build())
            }
            Part::Stepper => {
                Box::new(number_field(Signal::new(Some(1.0_f64))).stepper_style(body_style))
            }
            Part::Overflow => Box::new(
                toolbar()
                    .overflow_style(body_style)
                    .child(test_box(500.0, 28.0))
                    .child(test_box(500.0, 28.0)),
            ),
            Part::Combo => Box::new(
                combobox::<String>(Signal::new(String::new()))
                    .options(Signal::new(vec!["Alpha".into(), "Beta".into()]))
                    .option_label(|s| s.clone())
                    .panel_style(body_style),
            ),
            Part::Dropdown => Box::new(
                dropdown(Signal::new(1))
                    .option(1, "Alpha")
                    .option(2, "Beta")
                    .panel_style(body_style),
            ),
            Part::Calendar => Box::new(
                calendar_view(Signal::new(CalendarDate::from_ymd(2026, 9, 13)))
                    .panel_style(body_style),
            ),
            Part::DateCalendar => Box::new(
                date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13))))
                    .calendar_panel_style(body_style),
            ),
        };
        WidgetApp::root(widget)
    });
    let app = match part {
        Part::Toast => {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let queue = ToastQueue::new();
                // This is a style sampler: capture the viewport before the existing
                // deterministic on-screen pin, so first-capture reanchoring cannot
                // replace that coordinate. First-frame behavior has its own witness.
                queue.set_viewport_size(Size {
                    width: 800.0,
                    height: 400.0,
                });
                queue.push(
                    Toast::info("message")
                        .duration(Duration::from_secs(60))
                        .card_style(detached_style),
                );
                queue.pin_slide_coordinate_for_test(0, 1.0);
                queue
            })
        }
        Part::Tooltip => {
            let detached_app = app;
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let mut tooltip = TooltipOverlay::new()
                    .bubble_style(InkSurfaceStyle::default().surface(detached_style));
                tooltip.set_delay(Duration::ZERO);
                tooltip
            })
        }
        _ => app,
    };
    let mut rt = MountedApp(app);
    if matches!(
        part,
        Part::FindPanel | Part::FindSearch | Part::FindReplace | Part::FindButtons
    ) {
        rt.set_find_bar(openapp_widgets::find_bar_surface);
        let mut styles = FindBarStyles::default();
        match part {
            Part::FindPanel => styles.panel = style,
            Part::FindSearch => styles.search_field = InkSurfaceStyle::default().surface(style),
            Part::FindReplace => styles.replace_field = InkSurfaceStyle::default().surface(style),
            _ => styles.replace_button = InkSurfaceStyle::default().surface(style),
        }
        rt.set_find_bar_styles(styles);
    }
    SignalRuntime::flush();
    rt.layout(Size {
        width: 800.0,
        height: 400.0,
    });
    if matches!(part, Part::Combo | Part::Dropdown | Part::DateCalendar) {
        rt.dispatch_event(&{
            openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        SignalRuntime::flush();
        // Card `w3-33` — a Combobox opens through its list host: the press
        // writes `is_open` and the list mounts in the next layout pass (the same
        // frame, before paint). The other pickers mount at dispatch; the extra
        // layout is a no-op for them.
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
        rt.prepare_geometry();
        assert!(
            rt.popup_stack_depth() > 0,
            "{part:?}: popup path not opened"
        );
    }
    if matches!(
        part,
        Part::FindPanel | Part::FindSearch | Part::FindReplace | Part::FindButtons
    ) {
        rt.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Character("f".into()),
                modifiers: Modifiers::NONE
                    .with_accelerator(true)
                    .with_alt(matches!(part, Part::FindReplace | Part::FindButtons)),
                repeat: false,
            }
            .build(),
        );
        SignalRuntime::flush();
        rt.prepare_geometry();
    }
    if matches!(part, Part::Tooltip) {
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: openapp_geo::space::Point::new(10.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        SignalRuntime::flush();
        // Resolve the ordinary bubble child after the real zero-delay hover.
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
    }
    rt
}
fn marker_fills(
    p: &Recorder,
    color: Color,
) -> Vec<(openapp_geo::space::Rect<openapp_geo::space::Committed>, f32)> {
    p.mock
        .calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRrect {
                rect,
                radius,
                paint: Paint::Solid(c),
            } if *c == color => Some((*rect, *radius)),
            _ => None,
        })
        .collect()
}
fn probe(part: Part) {
    on_main(move || {
        for property in 0..4 {
            let old = Color::rgb(21, 73, 137);
            let new = Color::rgb(167, 41, 89);
            let bg = Signal::new(Paint::Solid(old));
            let radius = Signal::new(7.0);
            let border = Signal::new(Border::NONE);
            let shadow = Signal::new(Shadow::NONE);
            let style = SurfaceStyle::new()
                .background(bg.clone())
                .corner_radius(radius.clone())
                .border(border.clone())
                .shadow(shadow.clone());
            let mut rt = mount(part, style);
            let mut first = Recorder::default();
            rt.paint(&mut first);
            assert!(
                !marker_fills(&first, old).is_empty(),
                "{part:?}: part style never reached paint"
            );
            assert!(marker_fills(&first, old).iter().all(|(_, r)| *r == 7.0));
            rt.drain_pending_signal_dirty();
            rt.paint(&mut Recorder::default());
            assert!(
                !rt.arena().has_dirty_widgets(),
                "{part:?}: fixture not idle"
            );
            let next_border = Border::new(3.0, BorderStyle::Dashed, new);
            let next_shadow = Shadow::new(
                openapp_geo::space::Point::new(3.0, 6.0),
                3.0,
                Color::rgba(9, 17, 23, 150),
            )
            .with_spread(1.0);
            match property {
                0 => bg.set(Paint::Solid(new)),
                1 => radius.set(2.0),
                2 => border.set(next_border.clone()),
                _ => shadow.set(next_shadow),
            }
            SignalRuntime::flush();
            rt.drain_pending_signal_dirty();
            assert!(
                rt.arena().has_dirty_widgets(),
                "{part:?}: property {property} alone did not request redraw"
            );
            let mut after = Recorder::default();
            rt.paint(&mut after);
            let fills = marker_fills(&after, if property == 0 { new } else { old });
            assert!(!fills.is_empty(), "{part:?}: changed value not consumed");
            assert!(fills
                .iter()
                .all(|(_, r)| *r == if property == 1 { 2.0 } else { 7.0 }));
            if property == 2 {
                assert!(
                    after
                        .strokes
                        .iter()
                        .any(|(_, _, p, s)| matches!(p,Paint::Solid(c) if *c==new)
                            && *s == next_border.stroke()),
                    "{part:?}: border ignored"
                );
            }
            if property == 3 {
                for (rect, radius) in &fills {
                    let expected = surface_recorder::silhouette_pixels_sized(
                        &openapp_paint::Path::rounded_rect(*rect, *radius),
                        800,
                        400,
                    );
                    assert!(
                        after.silhouettes.iter().any(|path| {
                            surface_recorder::silhouette_pixels_sized(path, 800, 400) == expected
                        }),
                        "{part:?}: shadow silhouette disagrees with the part"
                    );
                }
                assert!(
                    after
                        .mock
                        .calls
                        .iter()
                        .any(|c| matches!(c,PaintCall::DrawShadow{shadow} if *shadow==next_shadow)),
                    "{part:?}: shadow ignored"
                );
            }
            if matches!(part, Part::Combo | Part::Dropdown | Part::DateCalendar) {
                let viewport = Size {
                    width: 800.0,
                    height: 400.0,
                };
                rt.tick(
                    &[openapp_platform::input_recipe::KeyDown {
                        key: Key::Escape,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build()],
                    viewport,
                    &mut Recorder::default(),
                );
                assert_eq!(
                    rt.popup_stack_depth(),
                    0,
                    "{part:?}: escape did not close popup"
                );
                let mut reopened = Recorder::default();
                rt.tick(
                    &[{
                        openapp_platform::input_recipe::MouseDown {
                            pos: openapp_geo::space::Point::new(10.0, 10.0),
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build()
                    }],
                    viewport,
                    &mut reopened,
                );
                assert!(
                    rt.popup_stack_depth() > 0,
                    "{part:?}: click did not reopen popup"
                );
                assert!(
                    !marker_fills(&reopened, if property == 0 { new } else { old }).is_empty(),
                    "{part:?}: reopening lost style"
                );
            }
        }
    });
}
macro_rules! cases {($($name:ident:$part:ident),*)=>{$(#[test]fn $name(){probe(Part::$part);})*};}
cases!(stepper:Stepper,overflow:Overflow,combobox_panel:Combo,dropdown_panel:Dropdown,toast_card:Toast,tooltip_bubble:Tooltip,find_panel:FindPanel,find_search:FindSearch,find_replace:FindReplace,find_buttons:FindButtons,calendar_panel:Calendar,date_calendar_panel:DateCalendar);

#[test]
fn overflow_style_survives_disappearance_and_resize_back() {
    on_main(|| {
        let old = Color::rgb(21, 73, 137);
        let new = Color::rgb(167, 41, 89);
        let bg = Signal::new(Paint::Solid(old));
        let mut rt = mount(Part::Overflow, SurfaceStyle::new().background(bg.clone()));
        let mut visible = Recorder::default();
        rt.paint(&mut visible);
        assert!(!marker_fills(&visible, old).is_empty());
        rt.layout(Size {
            width: 1400.0,
            height: 400.0,
        });
        let mut hidden = Recorder::default();
        rt.paint(&mut hidden);
        assert!(marker_fills(&hidden, old).is_empty());
        bg.set(Paint::Solid(new));
        SignalRuntime::flush();
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
        let mut back = Recorder::default();
        rt.paint(&mut back);
        assert!(!marker_fills(&back, new).is_empty());
    });
}

#[test]
fn queued_toast_keeps_its_own_reactive_card_style() {
    on_main(|| {
        let queue = ToastQueue::with_max_visible(1);
        queue.push(Toast::info("first").duration(Duration::from_secs(60)));
        let bg = Signal::new(Paint::Solid(Color::rgb(21, 73, 137)));
        queue.push(
            Toast::info("second")
                .duration(Duration::from_secs(60))
                .card_style(SurfaceStyle::new().background(bg.clone())),
        );
        assert_eq!(queue.queued_count(), 1);
        let presenter = queue.clone();
        let app = {
            let detached_app = WidgetApp::new_once(|| WidgetApp::root(test_box(800.0, 400.0)));
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || presenter)
        };
        let mut rt = MountedApp(app);
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
        let mut first = Recorder::default();
        rt.paint(&mut first);
        assert!(marker_fills(&first, Color::rgb(21, 73, 137)).is_empty());
        let promoted = Color::rgb(167, 41, 89);
        bg.set(Paint::Solid(promoted));
        queue.dismiss(0);
        queue.pin_slide_coordinate_for_test(0, 1.0);
        SignalRuntime::flush();
        rt.mark_root_paint_dirty_window_scoped();
        let mut second = Recorder::default();
        // Promotion changes the keyed ordinary child roster. Capture the real
        // frame that reconciles it, retaining the existing style assertion.
        rt.tick(
            &[],
            Size {
                width: 800.0,
                height: 400.0,
            },
            &mut second,
        );
        assert!(!marker_fills(&second, promoted).is_empty());
        bg.set(Paint::Solid(Color::rgb(37, 111, 69)));
        SignalRuntime::flush();
        rt.drain_pending_signal_dirty();
        assert!(rt.arena().has_dirty_widgets());
        let mut changed = Recorder::default();
        rt.paint(&mut changed);
        assert!(!marker_fills(&changed, Color::rgb(37, 111, 69)).is_empty());
    });
}

#[test]
fn tooltip_window_style_survives_target_change() {
    on_main(|| {
        use openapp_widget::Sizable;
        let bg = Signal::new(Paint::Solid(Color::rgb(21, 73, 137)));
        let bubble_bg = bg.clone();
        let app = {
            let detached_app = WidgetApp::new_once(|| {
                WidgetApp::root(
                    row()
                        .child(button("first").width(200.0).tooltip("first tip"))
                        .child(button("second").width(200.0).tooltip("second tip")),
                )
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let mut tooltip = TooltipOverlay::new()
                    .bubble_style(InkSurfaceStyle::new().background(bubble_bg));
                tooltip.set_delay(Duration::ZERO);
                tooltip
            })
        };
        let mut rt = MountedApp(app);
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
        for (x, label, color) in [
            (10.0, "first tip", Color::rgb(21, 73, 137)),
            (210.0, "second tip", Color::rgb(167, 41, 89)),
        ] {
            bg.set(Paint::Solid(color));
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: openapp_geo::space::Point::new(x, 10.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            SignalRuntime::flush();
            rt.layout(Size {
                width: 800.0,
                height: 400.0,
            });
            let live_labels: Vec<_> = rt
                .ax_hits()
                .into_iter()
                .filter(|hit| {
                    hit.node.state.live_region == Some(openapp_a11y::AxLiveRegion::Polite)
                })
                .filter_map(|hit| hit.node.name)
                .collect();
            assert_eq!(live_labels, vec![label.to_owned()]);
            let mut painter = Recorder::default();
            rt.paint(&mut painter);
            assert!(!marker_fills(&painter, color).is_empty());
        }
    });
}

#[test]
fn window_find_styles_survive_escape_and_keyboard_reopening() {
    on_main(|| {
        for part in [
            Part::FindPanel,
            Part::FindSearch,
            Part::FindReplace,
            Part::FindButtons,
        ] {
            let bg = Signal::new(Paint::Solid(Color::rgb(21, 73, 137)));
            let mut rt = mount(part, SurfaceStyle::new().background(bg.clone()));
            let mut first = Recorder::default();
            rt.paint(&mut first);
            assert!(!marker_fills(&first, Color::rgb(21, 73, 137)).is_empty());
            let viewport = Size {
                width: 800.0,
                height: 400.0,
            };
            rt.tick(
                &[openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::NONE,
                    repeat: false,
                }
                .build()],
                viewport,
                &mut Recorder::default(),
            );
            assert!(
                rt.find_bar_view().is_none(),
                "{part:?}: Escape did not close FindBar"
            );
            bg.set(Paint::Solid(Color::rgb(167, 41, 89)));
            SignalRuntime::flush();
            let mut back = Recorder::default();
            rt.tick(
                &[openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".into()),
                    modifiers: Modifiers::NONE
                        .with_accelerator(true)
                        .with_alt(matches!(part, Part::FindReplace | Part::FindButtons)),
                    repeat: false,
                }
                .build()],
                viewport,
                &mut back,
            );
            assert!(
                !marker_fills(&back, Color::rgb(167, 41, 89)).is_empty(),
                "{part:?}: reopen lost per-window configuration"
            );
        }
    });
}

#[test]
fn tooltip_natural_bubble_reserves_border_without_compressing_padding() {
    on_main(|| {
        let color = Color::rgb(21, 73, 137);
        let capture = |width| {
            let mut rt = mount(
                Part::Tooltip,
                SurfaceStyle::new()
                    .background(Paint::Solid(color))
                    .border(Border::solid(width, color)),
            );
            let mut painter = Recorder::default();
            rt.paint(&mut painter);
            marker_fills(&painter, color)[0].0.size
        };
        let a = capture(0.0);
        let b = capture(8.0);
        assert_eq!(
            b,
            Size {
                width: a.width + 16.0,
                height: a.height + 16.0
            }
        );
    });
}
