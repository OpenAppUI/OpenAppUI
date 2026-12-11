//! **A picker's popup never covers its trigger's focus ring** (card `w3-37`).
//!
//! Every picker opens its popup `PopupAnchor::below()` at offset 0 and the
//! popup paints in the overlay pass, on top of the page. The ring the trigger
//! wears while focused is ink OUTSIDE the trigger's box (its armed reach,
//! `Widget::paint_overflow`), so a popup placed flush against the box painted
//! over the ring's bottom edge. A directional anchor resolves against the
//! target's armed ink reach: the popup starts past the ring, the picker's
//! offset stays 0.
//!
//! Each arm focuses the picker by keyboard (a visible ring), records every
//! ring-colored pixel around the ring bearer while the popup is CLOSED, opens
//! the popup by keyboard and requires every one of those pixels to still be
//! ring-colored — on all four edges, the row under the box included. The
//! precondition lines prove the ring and the popup are really there, so no
//! arm passes vacuously. All six pickers, light and dark.
//!
//! Two arms. The pixel arm reads the four pickers whose trigger keeps its
//! ring while open (Combobox, Dropdown, DatePicker, ColorWell). The geometry
//! arm reads all six — MenuButton and Breadcrumb open a `Modal` popup that
//! takes focus, so their ring is (rightly) gone while open, and the arm pins
//! that the popup still never meets the armed reach. It also pins the
//! Breadcrumb's list under the "…" chip that opened it.
//!
//! Negative control (measured, pre-fix, anchor at offset 0): the ring's two
//! bottom rows read the popup panel on the Combobox, Dropdown and ColorWell
//! (light and dark); the DatePicker's calendar paints no panel yet (card
//! `w3-38`), so its arm is the guard; the Breadcrumb's list dropped from the
//! breadcrumb's left edge, under chip "a".
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::{defaults, Theme};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, spacer_of, Combobox};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 420.0,
};

/// One picker: its builder, the type name of the widget that wears the ring,
/// the keys that move the keyboard to its opener and open it, and whether
/// the trigger keeps focus (and so its ring) while the popup is open — an
/// `Accessory` popup, or one that leaves focus on the trigger. A `Modal`
/// popup takes focus: its trigger wears no ring while open (its open state
/// is the OPEN wash), so only the geometry arm reads it.
struct Picker {
    name: &'static str,
    build: fn() -> Box<dyn Widget>,
    ring_bearer: &'static str,
    open: &'static [Key],
    keeps_focus: bool,
}

fn pickers() -> Vec<Picker> {
    vec![
        Picker {
            name: "Combobox",
            build: || {
                Box::new(
                    Combobox::new(Signal::new(String::new()))
                        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
                        .option_label(|s: &String| s.clone()),
                )
            },
            ring_bearer: "Combobox",
            open: &[Key::ArrowDown],
            keeps_focus: true,
        },
        Picker {
            name: "Dropdown",
            build: || {
                Box::new(
                    openapp_widgets::dropdown(Signal::new("a"))
                        .option("a", "Apple")
                        .option("b", "Banana"),
                )
            },
            ring_bearer: "Dropdown",
            open: &[Key::Space],
            keeps_focus: true,
        },
        Picker {
            name: "DatePicker",
            build: || {
                Box::new(openapp_widgets::date_picker(Signal::new(Some(
                    openapp_widgets::CalendarDate::from_ymd(2026, 1, 1),
                ))))
            },
            ring_bearer: "DatePicker",
            open: &[Key::Space],
            keeps_focus: true,
        },
        Picker {
            name: "ColorWell",
            build: || {
                Box::new(openapp_widgets::color_well(Signal::new(Some(
                    openapp_paint::Color::rgb(128, 128, 128),
                ))))
            },
            ring_bearer: "ColorWell",
            open: &[Key::Space],
            keeps_focus: true,
        },
        Picker {
            name: "MenuButton",
            build: || {
                use openapp_platform_services::{MenuDef, MenuItem};
                Box::new(openapp_widgets::menu_button(MenuDef::new(
                    "Format",
                    vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.behav_45.behav_w337_popup_clears_the_ring.rs:121", openapp_signals::Event::new())],
                )))
            },
            ring_bearer: "MenuButton",
            open: &[Key::Space],
            keeps_focus: false,
        },
        Picker {
            name: "Breadcrumb",
            build: || {
                Box::new(
                    openapp_widgets::breadcrumb(
                        Signal::new(["a", "b", "c", "d"].map(String::from).to_vec()),
                        |s: &String| s.clone(),
                    )
                    .collapse_threshold(2),
                )
            },
            ring_bearer: "Breadcrumb",
            // The cursor starts on the first chip; the ellipsis is next.
            open: &[Key::ArrowRight, Key::Space],
            keeps_focus: false,
        },
    ]
}

fn mount(theme: Theme, build: fn() -> Box<dyn Widget>) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    // Inset from the window edge on every side the ring reaches.
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(spacer_of(40.0)).child(
                openapp_widgets::row()
                    .child(spacer_of(40.0))
                    .child(column().child(build())),
            ),
        )
    })
    .theme(Signal::new(theme));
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
    h
}

fn bearer_rect(h: &mut HeadlessHarness<WidgetApp>, type_name: &str) -> Option<Rect> {
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(type_name))
        .first()?;
    h.widget_bounds(id)
}

fn popups(h: &mut HeadlessHarness<WidgetApp>) -> usize {
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .popup_stack_depth()
}

/// Every physical pixel around `r` (the box inflated by `reach` logical px)
/// whose color is the ring's, keyed by the edge it lies on.
fn ring_pixels(
    h: &mut HeadlessHarness<WidgetApp>,
    r: Rect,
    reach: f32,
    ring: [u8; 3],
) -> Vec<(usize, usize, &'static str)> {
    let (w, ph) = h.physical_size();
    let (w, ph) = (w as usize, ph as usize);
    let scale = w as f32 / WIN.width;
    let fb = h.framebuffer_rgba();
    let x0 = ((r.origin.x - reach) * scale).floor().max(0.0) as usize;
    let y0 = ((r.origin.y - reach) * scale).floor().max(0.0) as usize;
    let x1 = (((r.origin.x + r.size.width + reach) * scale).ceil() as usize).min(w);
    let y1 = (((r.origin.y + r.size.height + reach) * scale).ceil() as usize).min(ph);
    let (bx0, by0) = (r.origin.x * scale, r.origin.y * scale);
    let (bx1, by1) = (
        (r.origin.x + r.size.width) * scale,
        (r.origin.y + r.size.height) * scale,
    );
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y * w + x) * 4;
            let px = [fb[o], fb[o + 1], fb[o + 2]];
            if !px.iter().zip(ring).all(|(a, b)| a.abs_diff(b) <= 2) {
                continue;
            }
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let edge = if fy >= by1 - 0.5 * scale {
                "bottom"
            } else if fy <= by0 + 0.5 * scale {
                "top"
            } else if fx <= bx0 + 0.5 * scale {
                "left"
            } else if fx >= bx1 - 0.5 * scale {
                "right"
            } else {
                "inside"
            };
            out.push((x, y, edge));
        }
    }
    out
}

/// A picker opened by keyboard: the harness, the ring bearer's box and the
/// ring pixels recorded while closed.
type Opened = (
    HeadlessHarness<WidgetApp>,
    Rect,
    Vec<(usize, usize, &'static str)>,
);

/// Focus the picker by keyboard, walk to its opener, record the ring
/// pixels around the ring bearer while closed, then open it. Returns the
/// harness (popup open), the bearer's box and the closed ring pixels.
fn focus_and_open(p: &Picker, theme: &Theme, ring: [u8; 3], reach: f32) -> Result<Opened, String> {
    let mut h = mount(theme.clone(), p.build);
    let _ = h.press_key(Key::Tab);
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let (walk, last) = p.open.split_at(p.open.len() - 1);
    for k in walk {
        let _ = h.press_key(k.clone());
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let r = bearer_rect(&mut h, p.ring_bearer).ok_or(format!("no {} mounted", p.ring_bearer))?;
    let closed = ring_pixels(&mut h, r, reach, ring);
    if closed.is_empty() {
        return Err(format!(
            "precondition — the focused, closed picker shows no ring pixel around {r:?}"
        ));
    }
    let _ = h.press_key(last[0].clone());
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if popups(&mut h) == 0 {
        return Err(format!("precondition — {:?} opened no popup", p.open));
    }
    Ok((h, r, closed))
}

fn themes() -> [(&'static str, Theme); 2] {
    [("light", Theme::light()), ("dark", Theme::dark())]
}

fn ring_of(theme: &Theme) -> ([u8; 3], f32) {
    let ring = defaults::focus_outline(theme).resolve(theme).color;
    (
        [ring.r(), ring.g(), ring.b()],
        theme.focus_ring.offset + theme.focus_ring.width + 2.0,
    )
}

/// **Arm 1 — pixels.** A trigger that keeps its ring while its popup is open
/// keeps ALL of it: every ring pixel of the closed frame is still ring-colored
/// with the popup open, on all four edges, the row under the box included.
/// Non-vacuity: the TOP edge of the ring is still there while open (the ring
/// really stays; only the bottom is at stake).
#[test]
fn a_picker_popup_never_covers_its_trigger_focus_ring() {
    on_main(|| {
        let mut out = Vec::new();
        for (theme_name, theme) in themes() {
            let (ring, reach) = ring_of(&theme);
            for p in pickers().into_iter().filter(|p| p.keeps_focus) {
                let tag = format!("{} ({theme_name})", p.name);
                let (mut h, r, closed) = match focus_and_open(&p, &theme, ring, reach) {
                    Ok(v) => v,
                    Err(e) => {
                        out.push(format!("{tag}: {e}"));
                        continue;
                    }
                };
                let open: std::collections::HashSet<(usize, usize)> =
                    ring_pixels(&mut h, r, reach, ring)
                        .into_iter()
                        .map(|(x, y, _)| (x, y))
                        .collect();
                let top_open = closed
                    .iter()
                    .filter(|(x, y, e)| *e == "top" && open.contains(&(*x, *y)))
                    .count();
                if top_open == 0 {
                    out.push(format!(
                        "{tag}: precondition — the ring's top edge is gone with the popup open \
                         (the trigger lost focus; this arm needs a ring that stays)"
                    ));
                    continue;
                }
                let mut lost: std::collections::BTreeMap<&str, usize> = Default::default();
                for (x, y, edge) in &closed {
                    if !open.contains(&(*x, *y)) {
                        *lost.entry(edge).or_default() += 1;
                    }
                }
                if !lost.is_empty() {
                    out.push(format!(
                        "{tag}: opening the popup covered ring pixels (of {} around {r:?}), \
                         by edge: {lost:?}",
                        closed.len()
                    ));
                }
            }
        }
        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}

/// **Arm 2 — geometry, all six.** The committed popup rect never meets the
/// ring bearer's armed reach band (its box grown by `paint_overflow`), so no
/// popup can cover the ring whether or not it is drawn while open. The
/// Breadcrumb's ring is inside its chip (reach 0); its ellipsis list drops
/// from the "…" chip that opened it: the popup's left edge is that chip's
/// left edge, read from the ring the chip wears while closed: an inside ring
/// starts the theme's `focus_ring.offset` in from the chip's edge (1 px for
/// antialiasing).
#[test]
fn a_picker_popup_never_meets_its_trigger_armed_reach() {
    on_main(|| {
        let mut out = Vec::new();
        for (theme_name, theme) in themes() {
            let (ring, reach) = ring_of(&theme);
            for p in pickers() {
                let tag = format!("{} ({theme_name})", p.name);
                let (mut h, r, closed) = match focus_and_open(&p, &theme, ring, reach) {
                    Ok(v) => v,
                    Err(e) => {
                        out.push(format!("{tag}: {e}"));
                        continue;
                    }
                };
                let (band, popup) = {
                    let rt = h
                        .app_mut()
                        .runtime_mut(WindowId::MAIN)
                        .expect("MAIN runtime");
                    let id = rt.find(openapp_platform::query::Query::type_name(p.ring_bearer))[0];
                    let o = rt.arena().get(id).expect("bearer").paint_overflow();
                    let band: openapp_geo::Rect = openapp_geo::space::Rect::new(
                        r.origin.x - o.left,
                        r.origin.y - o.top,
                        r.size.width + o.left + o.right,
                        r.size.height + o.top + o.bottom,
                    );
                    let popup = rt
                        .popup_stack_topmost_id()
                        .and_then(|pid| rt.bounds_for_test_support().get(pid.widget_id()));
                    (band, popup)
                };
                let Some(popup) = popup else {
                    out.push(format!("{tag}: the open popup has no committed rect"));
                    continue;
                };
                let meets = popup.origin.x < band.origin.x + band.size.width
                    && band.origin.x < popup.origin.x + popup.size.width
                    && popup.origin.y < band.origin.y + band.size.height
                    && band.origin.y < popup.origin.y + popup.size.height;
                if meets {
                    out.push(format!(
                        "{tag}: the popup {popup:?} meets the trigger's armed reach band {band:?}"
                    ));
                }
                if p.name == "Breadcrumb" {
                    let (w, _) = h.physical_size();
                    let scale = w as f32 / WIN.width;
                    let ring_x =
                        closed.iter().map(|(x, _, _)| *x).min().unwrap_or(0) as f32 / scale;
                    let chip_x = ring_x - theme.focus_ring.offset;
                    if (popup.origin.x - chip_x).abs() > 1.0 {
                        out.push(format!(
                            "{tag}: the ellipsis list drops from x = {}, not from the \"…\" chip \
                             at x = {chip_x}",
                            popup.origin.x
                        ));
                    }
                }
            }
        }
        assert!(out.is_empty(), "{}", out.join("\n"));
    });
}
