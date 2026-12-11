//! **The ColorWell swatch is a faithful readout** (owner veto on family 3,
//! 2026-09-25).
//!
//! The swatch's fill IS the bound colour. A hover or press wash over it would
//! show the user a colour that is not the value, so the swatch answers no
//! pointer rung: `supports` refuses `Hover` / `Active` (the way it refuses
//! `Background`), and pointer input over the swatch changes none of its
//! pixels. Pointer feedback is the click itself: a press opens the panel. The
//! frame keeps its other answers: keyboard focus still rings it.
//!
//! RED before the veto: `defaults::trigger_slots` washed the swatch on hover
//! and press, and `supports` accepted both rungs.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_paint::Color;
use openapp_platform::event::{Key, Modifiers, MouseButton};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{StyleTarget, Styleable};
use openapp_widget::WidgetApp;
use openapp_widgets::{color_well, column, row, spacer_of, ColorWell};

use crate::common::on_main;

/// Tall enough that the panel a press opens hangs BELOW the swatch and leaves
/// it in view.
const WIN: Size = Size {
    width: 320.0,
    height: 480.0,
};
const INSET: f32 = 24.0;
/// Outside the swatch and the panel, inside the window.
const PARK: Point = Point::new(310.0, 8.0);
/// Pixels past the bounds a focus ring may reach.
const HALO: f32 = 6.0;
const BOUND: Color = Color::rgb(0x33, 0x99, 0x66);

fn well() -> ColorWell {
    color_well(Signal::new(Some(BOUND)))
}

fn mount() -> (HeadlessHarness<WidgetApp>, Rect) {
    let app = WidgetApp::new(|| {
        WidgetApp::root(
            column()
                .child(spacer_of(INSET))
                .child(row().child(spacer_of(INSET)).child(well())),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: PARK,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let probe = Point::new(INSET + 6.0, INSET + 6.0);
    let bounds = h
        .hit_chain(probe)
        .into_iter()
        .find(|e| e.type_name.rsplit("::").next() == Some("ColorWell"))
        .map(|e| e.bounds)
        .expect("harness control: the ColorWell is under its own top-left corner");
    (h, bounds)
}

/// The window's pixels inside `r` grown by `grow` (negative shrinks), as
/// `((x, y), rgba)`.
fn pixels(h: &mut HeadlessHarness<WidgetApp>, r: Rect, grow: f32) -> Vec<((u32, u32), [u8; 4])> {
    let (w, hh) = h.physical_size();
    let s = w as f32 / WIN.width;
    let rgba = h.framebuffer_rgba();
    let x0 = ((r.origin.x - grow) * s).max(0.0) as u32;
    let y0 = ((r.origin.y - grow) * s).max(0.0) as u32;
    let x1 = (((r.origin.x + r.size.width + grow) * s).max(0.0) as u32).min(w);
    let y1 = (((r.origin.y + r.size.height + grow) * s).max(0.0) as u32).min(hh);
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let o = ((y * w + x) * 4) as usize;
            out.push(((x, y), [rgba[o], rgba[o + 1], rgba[o + 2], rgba[o + 3]]));
        }
    }
    out
}

fn changed(a: &[((u32, u32), [u8; 4])], b: &[((u32, u32), [u8; 4])]) -> usize {
    a.iter().zip(b).filter(|(p, q)| p.1 != q.1).count()
}

#[test]
fn the_swatch_supports_no_pointer_rung() {
    on_main(|| {
        let w = well();
        let accepted: Vec<StyleTarget> = [StyleTarget::Hover, StyleTarget::Active]
            .into_iter()
            .filter(|t| w.supports(*t))
            .collect();
        assert!(
            accepted.is_empty(),
            "the ColorWell swatch accepts {accepted:?} — its fill is the bound colour, so a \
             pointer rung would wash the value it reads out"
        );
    });
}

#[test]
fn hover_and_press_change_no_swatch_pixel() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (mut h, bounds) = mount();
        let rest = pixels(&mut h, bounds, 0.0);
        let centre = Point::new(
            bounds.origin.x + bounds.size.width / 2.0,
            bounds.origin.y + bounds.size.height / 2.0,
        );

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: centre,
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
        let hover = pixels(&mut h, bounds, 0.0);
        let hovered = changed(&rest, &hover);

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: centre,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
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
        let press = pixels(&mut h, bounds, 0.0);
        let pressed = changed(&rest, &press);

        assert!(
            hovered == 0 && pressed == 0,
            "pointer input over the ColorWell swatch changed its pixels (hover {hovered}, \
             press {pressed} of {}) — the swatch must read out the bound colour unwashed",
            rest.len()
        );
    });
}

#[test]
fn the_frame_still_rings_on_keyboard_focus() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let (mut h, bounds) = mount();
        let rest = pixels(&mut h, bounds, HALO);
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let focused = pixels(&mut h, bounds, HALO);
        assert!(
            changed(&rest, &focused) > 0,
            "keyboard focus on the ColorWell changed no pixel within its bounds + {HALO}px — \
             the frame lost its focus ring with the pointer rungs"
        );
    });
}
