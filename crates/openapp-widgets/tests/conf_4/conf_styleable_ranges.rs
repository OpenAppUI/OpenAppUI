//! Each range must implement the real shared trait before the runtime probes
//! can execute. The probes compile with this target and RUN in-process (card
//! `w5-58`: they were trybuild `.pass` fixtures, 90–355 s each per loop).
#[path = "../styleable_roster/mod.rs"]
mod ranges_roster;
#[test]
fn slider_shared_axes_are_live_and_support_is_honest() {
    range_slider_single::run();
}
#[test]
fn range_slider_shared_axes_are_live_and_support_is_honest() {
    range_slider_dual::run();
}
#[test]
fn dial_shared_axes_are_live_and_support_is_honest() {
    range_dial::run();
}
#[test]
fn range_stock_pointer_rungs_declare_only_wash() {
    range_stock_packs::run();
}
#[test]
fn the_shared_styleable_roster_includes_every_range_control() {
    let roster = ranges_roster::roster();
    let missing: Vec<_> = ["Slider", "RangeSlider", "Dial"]
        .into_iter()
        .filter(|name| !roster.iter().any(|case| case.name == *name))
        .collect();
    assert!(
        missing.is_empty(),
        "ranges missing from the actual shared soundness roster: {missing:?}"
    );
}

#[test]
fn existing_button_proves_the_runtime_probe_is_executable() {
    range_button_control::run();
}

#[test]
fn range_roster_names_the_primary_geometry_and_wash_ground() {
    use ranges_roster::PrimaryGeometry;
    let cases = ranges_roster::roster();
    for (name, geometry) in [
        ("Slider", PrimaryGeometry::SliderThumb),
        ("RangeSlider", PrimaryGeometry::RangeThumbs),
        ("Dial", PrimaryGeometry::DialIndicator),
    ] {
        let case = cases.iter().find(|case| case.name == name).unwrap();
        assert_eq!(
            case.primary,
            Some((geometry, openapp_style::GroundRole::Primary))
        );
    }
}

/// The shared range probe.
mod range_probe {
    use openapp_geo::{Insets, Point, Size};
    use openapp_paint::{Color, Paint};
    use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
    use openapp_style::{Style, StyleTarget, Styleable};
    use openapp_widget::{Styled, Widget, WidgetApp};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    const A: Color = Color::rgb(241, 12, 169);
    const B: Color = Color::rgb(9, 231, 103);
    fn apply<W: Styleable>(w: W, target: StyleTarget, c: Color) -> W {
        let s = Style::default().with_background(Paint::Solid(c));
        match target {
            StyleTarget::Background => w.style(s),
            StyleTarget::Hover => w.hover_style(s),
            StyleTarget::Focus => w.focus_style(s),
            StyleTarget::Active => w.active_style(s),
            StyleTarget::Disabled => w.disabled_style(s),
            _ => panic!("unexpected state target"),
        }
    }
    fn picture<W: Widget + Styleable + 'static>(
        make: fn(bool) -> W,
        target: StyleTarget,
        color: Color,
    ) -> Vec<u8> {
        let app = WidgetApp::new(move || {
            WidgetApp::root(apply(make(target == StyleTarget::Disabled), target, color))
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
        let hit = h
            .find(openapp_platform::query::Query::label("range style witness"))
            .unique_ax()
            .expect("accessible label identifies the exact surface owner");
        let r = hit.bounds.expect("laid out accessible control");
        let p = Point::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        match target {
            StyleTarget::Hover | StyleTarget::Active => {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                if target == StyleTarget::Active {
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos: p,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                }
            }
            StyleTarget::Focus => {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                assert_eq!(
                    h.focused_widget(),
                    hit.widget_id(),
                    "focus must reach the named control"
                );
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
        h.framebuffer_rgba()
    }
    pub(super) fn verify<W: Widget + Styleable + Styled + 'static>(make: fn(bool) -> W) {
        openapp_widgets_testkit::on_main(move || {
            let rt = openapp_widget::Runtime::new(WindowId::MAIN);
            for target in [
                StyleTarget::Background,
                StyleTarget::Hover,
                StyleTarget::Focus,
                StyleTarget::Active,
                StyleTarget::Disabled,
            ] {
                assert!(
                    rt.scope_run(|| make(false).supports(target)),
                    "range must expose the primary surface and {target:?}"
                );
                assert_ne!(
                    picture(make, target, A),
                    picture(make, target, B),
                    "accepted {target:?} must reach real input-driven pixels"
                );
            }
            for target in [
                StyleTarget::Padding,
                StyleTarget::CornerRadius,
                StyleTarget::Outline,
                StyleTarget::Shadow,
                StyleTarget::Border,
            ] {
                let accepted = rt.scope_run(|| make(false).supports(target));
                let built = catch_unwind(AssertUnwindSafe(|| {
                    rt.scope_run(|| {
                        let w = make(false);
                        match target {
                            StyleTarget::Padding => {
                                let _ = w.padding(Insets::uniform(7.0));
                            }
                            StyleTarget::CornerRadius => {
                                let _ = w.corner_radius(11.0);
                            }
                            StyleTarget::Outline => {
                                let _ = w.outline(openapp_style::Outline::new(3.0, 2.0, A));
                            }
                            StyleTarget::Shadow => {
                                let _ = w.shadow(openapp_paint::Shadow::NONE);
                            }
                            StyleTarget::Border => {
                                let _ = w.border(openapp_style::Border::NONE);
                            }
                            _ => unreachable!(),
                        }
                    })
                }))
                .is_ok();
                assert_eq!(
                    accepted, built,
                    "supports({target:?}) and builder acceptance disagree"
                );
            }
            assert!(
                !rt.scope_run(|| make(false).supports(StyleTarget::Selected)),
                "continuous range/ordinary Button has no persistent selected state"
            );
            assert!(
                catch_unwind(AssertUnwindSafe(|| rt.scope_run(|| {
                    let _ = make(false)
                        .selected_style(Style::default().with_background(Paint::Solid(A)));
                })))
                .is_err(),
                "unsupported selected slot must reject an explicit declaration"
            );
            rt.scope_run(|| {
                let w = make(false)
                    .background(Paint::Solid(A))
                    .style(Style::default().with_background(Paint::Solid(B)));
                let slots = w.style_slots();
                let declared = slots.base.as_ref().expect("one declaration storage");
                let exposed = w
                    .style_properties()
                    .expect("runtime reads the same declaration");
                assert!(
                    std::ptr::eq(declared, exposed),
                    "axes and runtime must share the actual storage"
                );
                let signal = openapp_signals::Signal::new(Paint::Solid(A));
                let w = make(false).background(signal.clone());
                let before = openapp_style::resolve_style_slots(
                    &openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light()),
                    w.style_slots(),
                    &Default::default(),
                    Default::default(),
                    Default::default(),
                );
                signal.set(Paint::Solid(B));
                let after = openapp_style::resolve_style_slots(
                    &openapp_style::ComputedStyle::from_theme(&openapp_style::Theme::light()),
                    w.style_slots(),
                    &Default::default(),
                    Default::default(),
                    Default::default(),
                );
                let Paint::Solid(before) = before.fill(&openapp_style::Theme::light()) else {
                    panic!("solid declaration")
                };
                let Paint::Solid(after) = after.fill(&openapp_style::Theme::light()) else {
                    panic!("solid declaration")
                };
                assert_eq!(before, A);
                assert_eq!(after, B, "reactive declaration remains live");
            });
        });
    }
}

/// In-process probe.
mod range_slider_single {
    use super::range_probe::verify;
    use openapp_widgets::Accessible as _;
    pub(super) fn run() {
        verify(|disabled| {
            openapp_widgets::slider(openapp_signals::Signal::new(0.35))
                .range(0.0, 1.0)
                .disabled(disabled)
                .accessibility_label("range style witness")
        });
    }
}

/// In-process probe.
mod range_slider_dual {
    use super::range_probe::verify;
    use openapp_widgets::Accessible as _;
    pub(super) fn run() {
        verify(|disabled| {
            openapp_widgets::range_slider(openapp_signals::Signal::new((0.25, 0.7)))
                .range(0.0, 1.0)
                .disabled(disabled)
                .accessibility_label("range style witness")
        });
    }
}

/// In-process probe.
mod range_dial {
    use super::range_probe::verify;
    use openapp_widgets::Accessible as _;
    pub(super) fn run() {
        verify(|disabled| {
            openapp_widgets::dial(openapp_signals::Signal::new(0.35))
                .range(0.0, 1.0)
                .disabled(disabled)
                .accessibility_label("range style witness")
        });
    }
}

/// In-process probe.
mod range_stock_packs {
    use openapp_style::{Style, StyleSlots, Theme};
    fn check(name: &str, theme: &Theme, slots: StyleSlots) {
        assert!(
            slots.selected.is_none(),
            "continuous ranges have no persistent selected state"
        );
        for (state, slot) in [
            ("hover", slots.hover),
            ("focus", slots.focus),
            ("active", slots.active),
        ] {
            let s = slot.unwrap_or_default();
            // Pointer states may declare wash, not a replacement of the ground.
            if state != "focus" {
                let state_kind = if state == "hover" {
                    openapp_style::defaults::WashState::Hover
                } else {
                    openapp_style::defaults::WashState::Pressed
                };
                // Proposed primary surface: interactive handles, GroundRole::Primary.
                // Coordinator gate must confirm that mapping before implementation.
                assert_eq!(
                    s.wash,
                    Some(openapp_style::defaults::wash(
                        theme,
                        openapp_style::GroundRole::Primary,
                        state_kind
                    )),
                    "{name} {state} must derive its wash from its declared ground"
                );
            }
            assert!(
                s.background.is_none() && s.color.is_none() && s.opacity.is_none(),
                "{name} {state} replaces ground/ink or dims instead of washing"
            );
            if state != "focus" {
                let mut rest = s.clone();
                rest.wash = None;
                assert_eq!(
                    format!("{rest:?}"),
                    format!("{:?}", Style::default()),
                    "{name} pointer rung declares something besides wash"
                );
            }
        }
    }
    pub(super) fn run() {
        for theme in [Theme::light(), Theme::dark()] {
            check(
                "Slider",
                &theme,
                openapp_style::defaults::slider_slots(&theme),
            );
            check(
                "RangeSlider",
                &theme,
                openapp_style::defaults::range_slider_slots(&theme),
            );
            check("Dial", &theme, openapp_style::defaults::dial_slots(&theme));
        }
    }
}

/// In-process probe.
mod range_button_control {
    use super::range_probe::verify;
    pub(super) fn run() {
        verify(|disabled| openapp_widgets::button("range style witness").disabled(disabled));
    }
}
