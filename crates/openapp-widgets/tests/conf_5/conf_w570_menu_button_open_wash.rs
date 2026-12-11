//! **w5-70 — an open MenuButton shows its open wash on BOTH paint paths.**
//!
//! The trigger's OPEN state is its `selected` rung: the stock pack declares it
//! (the pressed wash on the trigger's surface ground), and the one surface
//! sequence (`paint_resolved_surface`) composes it over the fill. The built-in
//! chrome mixed that wash by hand (the composing-washes arm's last MenuButton
//! site); the STYLED chrome — any `.style(..)` declaration — resolved the rung
//! and then painted only `computed.fill`, so opening a styled trigger changed
//! NOTHING on screen (measured: 0 of 9216 trigger pixels at 4x, light and
//! dark, vs ~8000 on the built-in path). The arm cannot see a dropped wash:
//! nothing is mixed by hand there.
//!
//! The invariant, for the built-in and a styled trigger, light and dark, 1x
//! and 2x: opening the dropdown changes the trigger's own pixels (its surface
//! takes the open wash) — measured in the trigger's upper half, which neither
//! the popup nor its shadow reaches.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_style::{Style, Styleable, Theme};
use openapp_widget::WidgetApp;
use openapp_widgets::{column, menu_button, row};

const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.conf_5.conf_w570_menu_button_open_wash.rs:39", openapp_signals::Event::new()),
            MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.conf_5.conf_w570_menu_button_open_wash.rs:40", openapp_signals::Event::new()),
        ],
    )
}

/// The trigger's interior: its box less 3 px (clear of the border and ring),
/// upper half only — the open popup's drop shadow reaches up over the
/// trigger's bottom edge.
fn interior(h: &mut HeadlessHarness<WidgetApp>) -> Rect {
    let id = *h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .find(openapp_platform::query::Query::type_name("MenuButton"))
        .first()
        .expect("the trigger is mounted");
    let b = h.widget_bounds(id).expect("trigger bounds");
    Rect::new(
        b.origin.x + 3.0,
        b.origin.y + 3.0,
        b.size.width - 6.0,
        (b.size.height - 6.0) * 0.5,
    )
}

fn pixels(h: &mut HeadlessHarness<WidgetApp>, r: Rect, scale: f32) -> Vec<[u8; 3]> {
    let (w, _) = h.physical_size();
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    for y in
        (r.origin.y * scale).ceil() as u32..((r.origin.y + r.size.height) * scale).floor() as u32
    {
        for x in
            (r.origin.x * scale).ceil() as u32..((r.origin.x + r.size.width) * scale).floor() as u32
        {
            let o = ((y * w + x) * 4) as usize;
            out.push([fb[o], fb[o + 1], fb[o + 2]]);
        }
    }
    out
}

/// How many trigger pixels change when the dropdown opens (`None` when the
/// click did not open it — a precondition failure, reported as such).
fn changed_on_open(styled: bool, theme: Theme, scale: f32) -> Option<usize> {
    let app = WidgetApp::new(move || {
        let trigger = if styled {
            menu_button(def()).style(Style::default().with_corner_radius(6.0))
        } else {
            menu_button(def())
        };
        WidgetApp::root(column().child(row().child(trigger)))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        let __w606_mount_scale = scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.env().set_system_theme(theme);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let r = interior(&mut h);
    let closed = pixels(&mut h, r, scale);
    let at = Point::new(r.origin.x + 6.0, r.origin.y + r.size.height * 0.5);
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: at,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    // Park the pointer away so no hover layer rides along.
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(WINDOW.width - 10.0, WINDOW.height - 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let open = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
        == 1;
    let after = pixels(&mut h, r, scale);
    open.then(|| {
        closed
            .iter()
            .zip(&after)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 3))
            .count()
    })
}

// SEAM-TEST-TAXONOMY: cell=D3 × L4; kind=pixel-witness; mechanism=opening a MenuButton's dropdown paints its OPEN (`selected`) wash over the trigger surface through the one surface sequence — on the built-in chrome AND the styled chrome, light + dark, 1x + 2x
#[test]
fn an_open_menu_button_shows_its_open_wash_on_both_paint_paths() {
    crate::common::on_main(|| {
        let mut failures = Vec::new();
        for (path, styled) in [("built-in", false), ("styled", true)] {
            for theme in [Theme::light(), Theme::dark()] {
                let mode = if theme.is_dark() { "dark" } else { "light" };
                for scale in [1.0, 2.0] {
                    match changed_on_open(styled, theme.clone(), scale) {
                        None => failures.push(format!("{path} {mode} {scale}x: the click did not open the dropdown")),
                        Some(0) => failures.push(format!(
                            "{path} {mode} {scale}x: opening the dropdown changed no trigger pixel — the open wash is not painted"
                        )),
                        Some(_) => {}
                    }
                }
            }
        }
        assert!(failures.is_empty(), "[w5-70]\n{}", failures.join("\n"));
    });
}
