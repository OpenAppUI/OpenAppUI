//! w5-97: final configuration is checked at mount, never half-way through a chain.
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_style::Border;
use openapp_widget::{Styled, Widget, WidgetApp};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn message(value: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = value.downcast_ref::<String>() {
        s.clone()
    } else if let Some(s) = value.downcast_ref::<&str>() {
        (*s).into()
    } else {
        panic!("refusal must carry a diagnostic")
    }
}
fn refuses_at_mount(
    make: impl Fn(bool) -> Box<dyn Widget> + Send + 'static,
    builders: &[&'static str],
) {
    let builders = builders.to_vec();
    crate::common::on_main(move || {
        let mut messages = Vec::new();
        for reverse in [false, true] {
            let built = catch_unwind(AssertUnwindSafe(|| {
                openapp_widget::build_arena::paint_build(|| make(reverse))
            }));
            assert!(
                built.is_ok(),
                "w5-97: builder chain refused before mount, reverse={reverse}: {}",
                built
                    .as_ref()
                    .err()
                    .map(|_| "premature panic")
                    .unwrap_or("")
            );
            let pending = std::cell::RefCell::new(Some(built.unwrap()));
            let refusal = catch_unwind(AssertUnwindSafe(|| {
                let app =
                    WidgetApp::new(move || WidgetApp::root(pending.borrow_mut().take().unwrap()));
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 320.0,
                        height: 120.0,
                    };
                    openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                        .unpainted()
                        .install(__w606_mount_app)
                };
                h.tick();
            }))
            .expect_err("incompatible final configuration must refuse at mount");
            let diagnostic = message(refusal);
            for name in &builders {
                assert!(
                    diagnostic.contains(name),
                    "diagnostic must name {name}: {diagnostic}"
                );
            }
            messages.push(diagnostic);
        }
        assert_eq!(
            messages[0], messages[1],
            "the same configuration has the same mount refusal"
        );
    });
}
#[test]
fn time_frameless_border_refuses_at_mount_in_both_orders() {
    refuses_at_mount(
        |reverse| {
            let w = openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::default()));
            Box::new(if reverse {
                w.frameless().border(Border::NONE)
            } else {
                w.border(Border::NONE).frameless()
            })
        },
        &["TimePicker", "frameless", "border"],
    );
}
#[test]
fn well_glyph_border_refuses_at_mount_in_both_orders() {
    refuses_at_mount(
        |reverse| {
            let w = openapp_widgets::color_well(Signal::new(Some(Color::rgb(0, 0, 0))));
            Box::new(if reverse {
                w.glyph("A").border(Border::NONE)
            } else {
                w.border(Border::NONE).glyph("A")
            })
        },
        &["ColorWell", "glyph", "border"],
    );
}
#[test]
fn well_icon_border_refuses_at_mount_in_both_orders() {
    refuses_at_mount(
        |reverse| {
            let w = openapp_widgets::color_well(Signal::new(Some(Color::rgb(0, 0, 0))));
            let icon = (*openapp_icons::shared_icon(openapp_icons::OpenIcon::CloseX)).clone();
            Box::new(if reverse {
                w.icon(icon).border(Border::NONE)
            } else {
                w.border(Border::NONE).icon(icon)
            })
        },
        &["ColorWell", "icon", "border"],
    );
}

fn time_target(
    w: openapp_widgets::TimePicker,
    target: openapp_style::StyleTarget,
) -> openapp_widgets::TimePicker {
    use openapp_style::{Style, StyleTarget as T, Styleable};
    match target {
        T::Background => w.background(Color::rgb(1, 2, 3)),
        T::Padding => w.padding(2.0),
        T::Border => w.border(Border::NONE),
        T::CornerRadius => w.corner_radius(3.0),
        T::Shadow => w.shadow(openapp_style::ShadowStyle::NONE),
        T::Outline => w.outline(openapp_style::Outline::NONE),
        T::Hover => w.hover_style(Style::default().with_color(Color::rgb(1, 2, 3))),
        T::Focus => w.focus_style(Style::default().with_color(Color::rgb(1, 2, 3))),
        T::Active => w.active_style(Style::default().with_color(Color::rgb(1, 2, 3))),
        _ => panic!("not a conditional time target"),
    }
}
#[test]
fn every_frame_only_target_refuses_at_mount_in_both_orders() {
    use openapp_style::StyleTarget as T;
    for target in [
        T::Background,
        T::Padding,
        T::Border,
        T::CornerRadius,
        T::Shadow,
        T::Outline,
        T::Hover,
        T::Focus,
        T::Active,
    ] {
        refuses_at_mount(
            move |reverse| {
                let w = openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::default()));
                Box::new(if reverse {
                    time_target(w.frameless(), target)
                } else {
                    time_target(w, target).frameless()
                })
            },
            &["TimePicker", "frameless", target.name()],
        );
    }
}
#[test]
fn every_flat_well_box_target_refuses_at_mount_in_both_orders() {
    use openapp_style::StyleTarget as T;
    for target in [T::Border, T::CornerRadius, T::Shadow] {
        for icon in [false, true] {
            refuses_at_mount(
                move |reverse| {
                    let style = |w: openapp_widgets::ColorWell| match target {
                        T::Border => w.border(Border::NONE),
                        T::CornerRadius => w.corner_radius(3.0),
                        T::Shadow => w.shadow(openapp_style::ShadowStyle::NONE),
                        _ => unreachable!(),
                    };
                    let flat = |w: openapp_widgets::ColorWell| {
                        if icon {
                            w.icon(
                                (*openapp_icons::shared_icon(openapp_icons::OpenIcon::CloseX))
                                    .clone(),
                            )
                        } else {
                            w.glyph("A")
                        }
                    };
                    let w = openapp_widgets::color_well(Signal::new(Some(Color::rgb(0, 0, 0))));
                    Box::new(if reverse {
                        style(flat(w))
                    } else {
                        flat(style(w))
                    })
                },
                &[
                    "ColorWell",
                    if icon { "icon" } else { "glyph" },
                    target.name(),
                ],
            );
        }
    }
}
#[test]
fn valid_independent_chains_mount_and_paint_identically_in_both_orders() {
    crate::common::on_main(|| {
        use openapp_style::Styleable;
        for case in 0..2 {
            let mut frames = Vec::new();
            for reverse in [false, true] {
                let app = WidgetApp::new(move || {
                    let w: Box<dyn Widget> = match case {
                        0 => {
                            let w = openapp_widgets::time_picker(Signal::new(
                                openapp_widgets::Time::default(),
                            ));
                            let w = if reverse {
                                w.frameless().color(Color::rgb(30, 40, 50))
                            } else {
                                w.color(Color::rgb(30, 40, 50)).frameless()
                            };
                            assert!(!w.supports(openapp_style::StyleTarget::Border));
                            Box::new(w)
                        }
                        _ => {
                            let w =
                                openapp_widgets::color_well(Signal::new(Some(Color::rgb(0, 0, 0))));
                            let w = if reverse {
                                w.glyph("A").outline(openapp_style::Outline::NONE)
                            } else {
                                w.outline(openapp_style::Outline::NONE).glyph("A")
                            };
                            assert!(!w.supports(openapp_style::StyleTarget::Border));
                            Box::new(w)
                        }
                    };
                    WidgetApp::root(w)
                });
                let mut h = {
                    let __w606_mount_app = app;
                    let __w606_mount_size = Size {
                        width: 320.0,
                        height: 120.0,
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
                frames.push(h.framebuffer_rgba());
            }
            assert_eq!(
                frames[0], frames[1],
                "valid case {case}: builder order preserves pixels"
            );
        }
    });
}
