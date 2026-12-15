//! **Heat 1 / U5-5 + U6-10 — a two-state control's chrome is its resolved
//! slots: the resting frame, hollow and OFF track/knob never ride the
//! inherited TEXT ink, and the lit fill/ink is the `selected` slot alone.**
//!
//! Every arm mounts the REAL control in a window whose ground is a fixed grey
//! (it never follows the theme) and reads the framebuffer inside the
//! control's committed bounds.
//!
//! Resting arms (U5-5):
//! * an ancestor declares an UNPAINTABLE probe text colour (a magenta no role,
//!   pack or palette value has): no pixel of the unchecked Checkbox, the OFF
//!   Switch or the RadioGroup's dots carries the probe's signature, light and
//!   dark (the frame / OFF knob used to be that ink at 0x8C);
//! * dark host, stock ink: no pixel is the ink's luminance POLE (the hollow /
//!   OFF track used to be `ink.pole()` — pure black — not a surface);
//! * raising `Theme::lines.border` and turning on increase-contrast each
//!   change the resting look (the frame follows the line token).
//!
//! Lit arms (U6-10), each settled (the pointer parked off the control):
//! * a checked Checkbox / ON Switch whose `.selected_style(..)` declares a
//!   gradient of two unpaintable probe colours paints the probe and no pixel
//!   of the resolved primary (the gradient was flattened to `primary`);
//! * a declared TRANSPARENT lit fill paints no primary pixel;
//! * a RadioGroup whose selected border is declared ZERO-WIDTH inks its dot
//!   with the declared colour, never primary;
//! * guard: the stock checked box gets no stray resting frame (the resting
//!   base's border must not reach the lit reading).
//!
//! Construction note (heat 1 consolidation): lane D's U6-12 moves the
//! Checkbox / Switch binding into the constructor; [`make_checkbox`] and
//! [`make_switch`] are the ONLY two construction sites here.

#![forbid(unsafe_code)]

use std::time::Duration;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, LinearGradient, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::window::empty_window_handle_for_test_support;
use openapp_platform::{App as _, WindowConfig, WindowId};
use openapp_signals::Signal;
use openapp_style::platform_bridge::force_system_theme_for_test;
use openapp_style::{AccessibilityPreferences, Border, BorderStyle, Style, Styleable as _, Theme};
use openapp_widget::{Sizable as _, Styled as _, Widget, WidgetApp};
use openapp_widgets::{checkbox, column, container, radio_group, switch};

type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
type WPoint = openapp_geo::space::Point<openapp_geo::space::Window>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

const VIEW: Size = Size {
    width: 240.0,
    height: 160.0,
};
/// The fixed window ground — never a theme value.
const GROUND: Color = Color::rgb(0x7E, 0x7E, 0x7E);
/// The ancestor text ink: a magenta no role, pack or palette value carries.
const PROBE: Color = Color::rgb(0xE6, 0x19, 0xC8);
/// The second unpaintable probe (a declared lit fill / lit border).
const PROBE_B: Color = Color::rgb(0xC8, 0xE6, 0x19);
const PARK: WPoint = WPoint::new(2.0, 2.0);

type Build = fn() -> Box<dyn Widget>;

fn make_checkbox() -> openapp_widgets::Checkbox {
    checkbox("", Signal::new(false))
}
fn make_switch() -> openapp_widgets::Switch {
    switch(Signal::new(false))
}
fn make_radio() -> openapp_widgets::RadioGroup<usize> {
    // Option 0 is picked, option 1 rests.
    radio_group(Signal::new(0usize)).option(0, "").option(1, "")
}

struct Stage {
    h: HeadlessHarness<WidgetApp>,
    _theme: Box<dyn std::any::Any>,
}

fn stage(host: &Theme, ink: Option<Color>, build: Build) -> Stage {
    let guard: Box<dyn std::any::Any> = Box::new(force_system_theme_for_test(host.clone()));
    let mut app = WidgetApp::new_once(move || {
        let ground = container()
            .width(VIEW.width)
            .height(VIEW.height)
            .background(Paint::Solid(GROUND))
            .align(openapp_geo::Alignment::Center)
            .body(column().child_boxed(build()));
        WidgetApp::root(match ink {
            Some(c) => ground.color(c),
            None => ground,
        })
    });
    let handle = empty_window_handle_for_test_support(WindowId::MAIN);
    app.window_created(
        WindowId::MAIN,
        &WindowConfig::default().title("h1-u55"),
        &handle,
    );
    let mut h = openapp_widgets_testkit::MountSpec::new(VIEW).install(app);
    h.tick_until_idle();
    Stage { h, _theme: guard }
}

impl Stage {
    fn bounds(&self, type_name: &str) -> Rect {
        let rt = self.h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        rt.bounds_snapshot_for_test()
            .into_iter()
            .find(|(id, _)| {
                rt.arena()
                    .get(*id)
                    .is_some_and(|w| w.type_name() == type_name)
            })
            .map(|(_, r)| r)
            .unwrap_or_else(|| panic!("no mounted {type_name}"))
    }
    /// Click the control's centre, park the pointer off it, settle every
    /// animation (the switch's slide, the radio's pop).
    fn toggle(&mut self, type_name: &str) {
        let r = self.bounds(type_name);
        let c = WPoint::new(
            r.origin.x + r.size.width * 0.5,
            r.origin.y + r.size.height * 0.5,
        );
        let _ = self.h.mouse_move(c);
        let _ = self.h.mouse_down(c);
        let _ = self.h.mouse_up(c);
        let _ = self.h.mouse_move(PARK);
        // The harness's one settle door (w6-06b5): advance the clock until
        // the switch's slide and the radio's pop are done.
        let _ = self.h.settle(Duration::from_millis(50), 40);
    }
    /// The RGBA pixels inside `type_name`'s committed bounds.
    fn pixels(&mut self, type_name: &str) -> Vec<[u8; 4]> {
        let r = self.bounds(type_name);
        let fb = self.h.framebuffer_rgba();
        let w = VIEW.width as usize;
        let (x0, y0) = (
            r.origin.x.floor().max(0.0) as usize,
            r.origin.y.floor().max(0.0) as usize,
        );
        let x1 = ((r.origin.x + r.size.width).ceil() as usize).min(w);
        let y1 = ((r.origin.y + r.size.height).ceil() as usize).min(VIEW.height as usize);
        let mut out = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let i = (y * w + x) * 4;
                out.push([fb[i], fb[i + 1], fb[i + 2], fb[i + 3]]);
            }
        }
        out
    }
}

fn near(p: [u8; 4], c: Color, tol: u8) -> bool {
    p[0].abs_diff(c.r()) <= tol && p[1].abs_diff(c.g()) <= tol && p[2].abs_diff(c.b()) <= tol
}
/// The probe's signature in a composited pixel: red AND blue well above green
/// (a blend of the magenta probe with any neutral or the blue accent keeps it;
/// no neutral, no `primary` and no `surface` has it).
fn rides_probe(p: [u8; 4]) -> bool {
    (p[0] as i32 - p[1] as i32) > 30 && (p[2] as i32 - p[1] as i32) > 30
}
fn differing(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
    a.iter()
        .zip(b)
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}
fn host_name(t: &Theme) -> &'static str {
    if t.is_dark() {
        "dark"
    } else {
        "light"
    }
}

const RESTING: [(&str, Build); 3] = [
    ("Checkbox", || Box::new(make_checkbox())),
    ("Switch", || Box::new(make_switch())),
    ("RadioGroup", || Box::new(make_radio())),
];

fn setup() {
    openapp_text::install_default_text_model_registry_factory();
    openapp_text::test_font::install_test_font();
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=an ancestor's unpaintable text ink reaches no resting chrome pixel of the unchecked Checkbox, the OFF Switch or the RadioGroup dots, light and dark
#[test]
fn resting_chrome_never_rides_the_inherited_text_ink() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            for (name, build) in RESTING {
                let mut s = stage(&host, Some(PROBE), build);
                let tinted = s
                    .pixels(name)
                    .into_iter()
                    .filter(|p| rides_probe(*p))
                    .count();
                if tinted > 0 {
                    failures.push(format!(
                        "{name} ({}): {tinted} resting chrome pixel(s) carry the ancestor's \
                        probe text ink",
                        host_name(&host)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-5] resting two-state chrome rides the inherited TEXT ink:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=in a dark window the unchecked Checkbox hollow and the OFF Switch track are a surface, never the cascaded ink's luminance pole
#[test]
fn the_dark_hollow_is_a_surface_not_the_inks_pole() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let host = Theme::dark();
        let pole = host.on_background.pole();
        let mut failures = Vec::new();
        for (name, build) in RESTING {
            let mut s = stage(&host, None, build);
            let at_pole = s
                .pixels(name)
                .into_iter()
                .filter(|p| near(*p, pole, 2))
                .count();
            if at_pole > 0 {
                failures.push(format!(
                    "{name} (dark): {at_pole} pixel(s) are the ink's pole {pole:?} — a hole, \
                    not the surface the control sits on"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-5] the dark resting interior is the text ink's pole:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=raising Theme::lines.border and turning on increase-contrast each change the resting look of the unchecked Checkbox, the OFF Switch and the RadioGroup, light and dark
#[test]
fn the_resting_frame_follows_the_line_token() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let prefs = AccessibilityPreferences::signal();
        let off = prefs.peek();
        let mut on = off;
        on.increase_contrast = true;
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            let mut heavier = host.clone();
            heavier.lines.border = 0xFF;
            for (name, build) in RESTING {
                let stock = stage(&host, None, build).pixels(name);
                let raised = stage(&heavier, None, build).pixels(name);
                if differing(&stock, &raised) == 0 {
                    failures.push(format!(
                        "{name} ({}): raising `lines.border` to 0xFF leaves its resting \
                        look unchanged",
                        host_name(&host)
                    ));
                }
                AccessibilityPreferences::set_system_for_test(on);
                let contrast = stage(&host, None, build).pixels(name);
                AccessibilityPreferences::set_system_for_test(off);
                if differing(&stock, &contrast) == 0 {
                    failures.push(format!(
                        "{name} ({}): increase-contrast leaves its resting look unchanged",
                        host_name(&host)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-5] the resting frame does not follow the line token:\n{}",
            failures.join("\n")
        );
    });
}

fn probe_gradient() -> Paint {
    // A real two-stop gradient (`solid_of` is None for it) whose axis ends at
    // x = 1: every pixel of the control lies in the pad beyond it, PROBE_B.
    Paint::LinearGradient(LinearGradient::new(
        Point::new(0.0, 0.0),
        Point::new(1.0, 0.0),
        vec![(0.0, PROBE), (1.0, PROBE_B)],
    ))
}

const LIT: [(&str, Build, Build); 2] = [
    (
        "Checkbox",
        || {
            Box::new(
                make_checkbox().selected_style(Style::default().with_background(probe_gradient())),
            )
        },
        || {
            Box::new(
                make_checkbox()
                    .selected_style(Style::default().with_background(Color::rgba(0, 0, 0, 0))),
            )
        },
    ),
    (
        "Switch",
        || {
            Box::new(
                make_switch().selected_style(Style::default().with_background(probe_gradient())),
            )
        },
        || {
            Box::new(
                make_switch()
                    .selected_style(Style::default().with_background(Color::rgba(0, 0, 0, 0))),
            )
        },
    ),
];

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=a settled checked Checkbox and a settled ON Switch paint a declared lit gradient of unpaintable probes and no pixel of the resolved primary; a declared transparent lit fill paints no primary pixel
#[test]
fn the_declared_lit_fill_wins_over_primary() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            let primary = host.primary;
            for (name, gradient, transparent) in LIT {
                let mut s = stage(&host, None, gradient);
                s.toggle(name);
                let px = s.pixels(name);
                let probe = px.iter().filter(|p| near(**p, PROBE_B, 3)).count();
                let prim = px.iter().filter(|p| near(**p, primary, 3)).count();
                if probe == 0 || prim > 0 {
                    failures.push(format!(
                        "{name} ({}), lit gradient: {probe} probe pixel(s), {prim} primary \
                        pixel(s) — the declared gradient must paint and primary must not",
                        host_name(&host)
                    ));
                }
                let mut s = stage(&host, None, transparent);
                s.toggle(name);
                let prim = s
                    .pixels(name)
                    .into_iter()
                    .filter(|p| near(*p, primary, 3))
                    .count();
                if prim > 0 {
                    failures.push(format!(
                        "{name} ({}), transparent lit fill: {prim} primary pixel(s) — a \
                        declared transparent fill paints nothing",
                        host_name(&host)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[U6-10] a declared `.selected_style(..)` fill loses to a primary \
            fallback:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural; mechanism=a RadioGroup whose selected border is declared zero-width inks the picked dot with the declared colour, never the theme primary
#[test]
fn a_zero_width_selected_border_still_inks_the_dot() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            let mut s =
                stage(&host, None, || {
                    Box::new(make_radio().selected_style(
                        Style::default().with_border(Border::new(0.0, BorderStyle::Solid, PROBE_B)),
                    ))
                });
            let px = s.pixels("RadioGroup");
            let probe = px.iter().filter(|p| near(**p, PROBE_B, 3)).count();
            let prim = px.iter().filter(|p| near(**p, host.primary, 3)).count();
            if probe == 0 || prim > 0 {
                failures.push(format!(
                    "RadioGroup ({}): {probe} declared-colour pixel(s), {prim} primary \
                    pixel(s) — the declared selected border colour inks the dot whatever its width",
                    host_name(&host)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[U6-10] a zero-width selected border falls back to primary:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=THEME × L5; kind=behavioural (guard); mechanism=the stock checked Checkbox box strokes no resting frame — the resting base's border never reaches the lit reading
#[test]
fn the_checked_box_gets_no_stray_frame() {
    openapp_widgets_testkit::on_main(|| {
        setup();
        let mut failures = Vec::new();
        for host in [Theme::light(), Theme::dark()] {
            let mut s = stage(&host, None, || Box::new(make_checkbox()));
            s.toggle("Checkbox");
            let frame = openapp_style::defaults::border(&host);
            let rt =
                s.h.app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
            rt.tick(&[], VIEW, &mut MockPainter::default());
            let mut p = MockPainter::default();
            rt.tick(
                &[],
                Size {
                    width: VIEW.width,
                    height: VIEW.height + 1.0,
                },
                &mut p,
            );
            let strays = p
                .calls
                .iter()
                .filter(|c| {
                    matches!(c,
                PaintCall::StrokeRrect { paint: Paint::Solid(c), .. } if *c == frame)
                })
                .count();
            if strays > 0 {
                failures.push(format!(
                    "Checkbox ({}), checked: {strays} stroke(s) in the resting frame ink",
                    host_name(&host)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[U5-5] the lit box carries the resting frame:\n{}",
            failures.join("\n")
        );
    });
}
