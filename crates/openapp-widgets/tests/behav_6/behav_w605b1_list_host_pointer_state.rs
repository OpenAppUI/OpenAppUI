//! **w6-05b1 — the popup list hosts' row pointer state is the runtime's.**
//!
//! w6-05a's sweep (`behav_w605a_item_pointer_state`) covers the collections;
//! this extends it to the list hosts of w6-05b1 — Menu, Dropdown's open list,
//! Combobox's open list and CommandPalette. Each is an `ItemHost<usize>`: the
//! runtime resolves the row under the pointer and the host paints it through
//! `paint_item`; Menu, Dropdown and Combobox also let the pointer move their
//! cursor (`ItemHost::moves_cursor`), so the lit row IS the cursor, and a
//! POINTER-set cursor leaves with the pointer while a KEY-set one stays
//! (ruling F2).
//!
//! Method (w6-05a's): a vertical sample line through the rows is compared with
//! the same line in a REST frame; the lit band is the run of differing pixels.
//! The band must be the hovered row's OWN published item frame (its AX item
//! rect) — the invariant, never a derived pitch. The rest frame is taken after
//! the pointer visited a row and left, so a host whose open state lights its
//! committed row (Dropdown, ruling F9) rests with its cursor empty.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, ScrollPhase, UiEvent, WindowId};
use openapp_platform_services::MenuItem;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Accessible as _, Widget, WidgetApp};
use openapp_widgets::{column, combobox, command_palette, dropdown, menu};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 360.0,
};

/// The label of row `k`.
fn row(k: usize) -> String {
    format!("Row {k:02}")
}

type Build = Rc<dyn Fn() -> Box<dyn Widget>>;

/// One list host: how to build it, how to open its rows, its container and
/// item roles, and whether a press activates (a Menu runs its command on the
/// press — no held state to observe).
struct Host {
    name: &'static str,
    build: Build,
    open: fn(&mut HeadlessHarness<WidgetApp>),
    container: AxRole,
    item: AxRole,
    scrolls: bool,
    moves_cursor: bool,
}

fn already_open(_: &mut HeadlessHarness<WidgetApp>) {}

fn roster(rows: usize) -> Vec<Host> {
    vec![
        Host {
            name: "Menu",
            build: Rc::new(|| {
                Box::new(menu((0..6).map(|k| MenuItem::item(row(k), None, "u48.fixture.crates.openapp-widgets.tests.behav_6.behav_w605b1_list_host_pointer_state.rs:65", openapp_signals::Event::new())).collect()))
            }),
            open: already_open,
            container: AxRole::Menu,
            item: AxRole::MenuItem,
            scrolls: false,
            moves_cursor: true,
        },
        Host {
            name: "Dropdown",
            build: Rc::new(move || {
                let mut d = dropdown(Signal::new(0usize)).accessibility_label("Choice");
                for k in 0..rows {
                    d = d.option(k, row(k));
                }
                Box::new(d)
            }),
            open: |h| {
                h.click_label("Choice");
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            },
            container: AxRole::ListBox,
            item: AxRole::ListBoxOption,
            scrolls: true,
            moves_cursor: true,
        },
        Host {
            name: "Combobox",
            build: Rc::new(move || {
                Box::new(
                    combobox::<String>(Signal::new(String::new()))
                        .options(Signal::new((0..rows).map(row).collect()))
                        .option_label(|s: &String| s.clone())
                        .min_chars_to_open(0)
                        .accessibility_label("Find"),
                )
            }),
            open: |h| {
                h.click_label("Find");
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            },
            container: AxRole::ListBox,
            item: AxRole::ListBoxOption,
            scrolls: true,
            moves_cursor: true,
        },
        Host {
            name: "CommandPalette",
            build: Rc::new(move || {
                Box::new(
                    command_palette::<String>(Signal::new(true))
                        .items(Signal::new((0..rows).map(row).collect())),
                )
            }),
            open: already_open,
            container: AxRole::ListBox,
            item: AxRole::ListBoxOption,
            scrolls: true,
            moves_cursor: false,
        },
    ]
}

struct Look {
    dark: bool,
    scale: f32,
    rtl: bool,
}

impl Look {
    fn name(&self) -> String {
        format!(
            "{} {}× {}",
            if self.dark { "dark" } else { "light" },
            self.scale,
            if self.rtl { "RTL" } else { "LTR" }
        )
    }
}

const PLAIN: Look = Look {
    dark: false,
    scale: 1.0,
    rtl: false,
};

fn mount(host: &Host, look: &Look) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let build = Rc::clone(&host.build);
    let theme = if look.dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(build())))
        .theme(Signal::new(theme));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .scale_factor(look.scale)
        .unpainted()
        .install(app);
    if look.rtl {
        h.app_mut()
            .set_layout_direction(WindowId::MAIN, LayoutDirection::Rtl);
    }
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (host.open)(&mut h);
    h
}

/// The published frame (window-local, logical) of the last node with `role`
/// announced as `label` (`None`: any label).
fn frame(h: &HeadlessHarness<WidgetApp>, role: AxRole, label: Option<&str>) -> Option<Rect> {
    h.ax_hits()
        .into_iter()
        .filter(|hit| {
            hit.node.role == role && label.is_none_or(|l| hit.announced_label.as_deref() == Some(l))
        })
        .filter_map(|hit| hit.bounds)
        .next_back()
}

/// The item whose published frame contains the window y `y`.
fn item_at(h: &HeadlessHarness<WidgetApp>, role: AxRole, x: f32, y: f32) -> Option<Rect> {
    h.ax_hits()
        .into_iter()
        .filter(|hit| hit.node.role == role)
        .filter_map(|hit| hit.bounds)
        .find(|b| b.contains(Point::new(x, y)))
}

/// The sample line's x inside a row: away from the leading text and from the
/// trailing checkmark / bar strip.
fn sample_x(item: Rect, rtl: bool) -> f32 {
    if rtl {
        item.origin.x + item.size.width * 0.3
    } else {
        item.origin.x + item.size.width * 0.7
    }
}

fn column_of(h: &mut HeadlessHarness<WidgetApp>, x: f32, span: Rect) -> Vec<(f32, [u8; 4])> {
    let (phys_w, _) = h.physical_size();
    let s = phys_w as f32 / WIN.width;
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    let mut y = span.origin.y.ceil();
    while y < span.origin.y + span.size.height - 1.0 {
        let (px, py) = ((x * s + s * 0.5) as u32, (y * s + s * 0.5) as u32);
        let o = ((py * phys_w + px) * 4) as usize;
        out.push((y, [fb[o], fb[o + 1], fb[o + 2], fb[o + 3]]));
        y += 1.0;
    }
    out
}

/// The runs of logical y where `lit` differs from `rest`.
fn lit_runs(lit: &[(f32, [u8; 4])], rest: &[(f32, [u8; 4])]) -> Vec<(f32, f32)> {
    let mut runs: Vec<(f32, f32)> = Vec::new();
    for ((y, a), (_, b)) in lit.iter().zip(rest) {
        if a != b {
            match runs.last_mut() {
                Some((_, end)) if (*y - *end - 1.0).abs() < 0.5 => *end = *y,
                _ => runs.push((*y, *y)),
            }
        }
    }
    runs
}

/// Exactly one lit band, and it is `item`'s own frame (to a pixel).
fn the_band_is(runs: &[(f32, f32)], item: Rect) -> Result<(), String> {
    let (top, bottom) = (item.origin.y, item.origin.y + item.size.height);
    match runs {
        [(a, b)] if (a - top).abs() <= 1.5 && (b + 1.0 - bottom).abs() <= 1.5 => Ok(()),
        _ => Err(format!(
            "lit runs {runs:?}, want one band over the item frame y {top}..{bottom}"
        )),
    }
}

/// A point well away from the open list (the window's far corner).
fn away() -> Point {
    Point::new(WIN.width - 4.0, WIN.height - 4.0)
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a pointer over a row of each w6-05b1 list host lights exactly that row — one band, the row's own published item frame — and moving it away leaves the rows at rest (a pointer-set cursor leaves with the pointer); Menu, Dropdown, Combobox, CommandPalette; light and dark, 1× and 2×, LTR and RTL; precondition: the hovered row is published with a frame
#[test]
fn a_pointer_over_a_list_hosts_row_lights_exactly_that_row() {
    on_main(|| {
        let mut failures = Vec::new();
        for dark in [false, true] {
            for scale in [1.0, 2.0] {
                for rtl in [false, true] {
                    let look = Look { dark, scale, rtl };
                    for host in roster(12) {
                        let d = format!("{} [{}]", host.name, look.name());
                        let mut h = mount(&host, &look);
                        let (Some(list), Some(item)) = (
                            frame(&h, host.container, None),
                            frame(&h, host.item, Some(&row(3))),
                        ) else {
                            failures.push(format!("{d}: precondition — the list and its row 3 are published with frames"));
                            continue;
                        };
                        let x = sample_x(item, rtl);
                        let over = Point::new(x, item.origin.y + item.size.height * 0.5);
                        h.mouse_move(over);
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        h.mouse_move(away());
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let rest = column_of(&mut h, x, list);
                        h.mouse_move(over);
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let lit = column_of(&mut h, x, list);
                        if let Err(e) = the_band_is(&lit_runs(&lit, &rest), item) {
                            failures.push(format!("{d}: pointer over row 3 — {e}"));
                        }
                        h.mouse_move(away());
                        {
                            let __w606_frame_count: u64 = 2;
                            let _ = h.now();
                            for _ in 0..__w606_frame_count {
                                let _ = h.tick();
                            }
                        };
                        let left = column_of(&mut h, x, list);
                        let runs = lit_runs(&left, &rest);
                        if !runs.is_empty() {
                            failures.push(format!(
                                "{d}: pointer moved away — rows still lit at {runs:?}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b1] a pointer over a list host's row lights exactly that row:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a held mouse-down on a list host's row keeps that row lit while held over it — Dropdown, Combobox, CommandPalette (a Menu runs its command on the press: no held state); precondition: the row is published with a frame
#[test]
fn a_held_press_on_a_list_hosts_row_keeps_it_lit() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster(12).into_iter().filter(|host| host.name != "Menu") {
            let mut h = mount(&host, &PLAIN);
            let (Some(list), Some(item)) = (
                frame(&h, host.container, None),
                frame(&h, host.item, Some(&row(3))),
            ) else {
                failures.push(format!(
                    "{}: precondition — the list and its row 3 are published with frames",
                    host.name
                ));
                continue;
            };
            let x = sample_x(item, false);
            let over = Point::new(x, item.origin.y + item.size.height * 0.5);
            h.mouse_move(over);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.mouse_move(away());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let rest = column_of(&mut h, x, list);
            h.mouse_move(over);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: over,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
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
            let held = column_of(&mut h, x, list);
            if let Err(e) = the_band_is(&lit_runs(&held, &rest), item) {
                failures.push(format!("{}: held down over row 3 — {e}", host.name));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b1] a held press keeps its row lit:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a wheel under a STILL pointer re-resolves the item: the lit band is the row now under the pointer (its published frame) — the scrolling list hosts Dropdown, Combobox, CommandPalette; precondition: the wheel moved the rows (the row under the pointer changed)
#[test]
fn a_wheel_under_a_still_pointer_lights_the_list_row_now_under_it() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster(40).into_iter().filter(|host| host.scrolls) {
            let mut h = mount(&host, &PLAIN);
            let (Some(list), Some(item)) = (
                frame(&h, host.container, None),
                frame(&h, host.item, Some(&row(3))),
            ) else {
                failures.push(format!(
                    "{}: precondition — the list and its row 3 are published with frames",
                    host.name
                ));
                continue;
            };
            let x = sample_x(item, false);
            let over = Point::new(x, item.origin.y + item.size.height * 0.5);
            h.mouse_move(over);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos: over,
                delta_x: 0.0,
                delta_y: 2.5 * item.size.height,
                modifiers: Modifiers::NONE,
                phase: ScrollPhase::Moved,
            });
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let lit = column_of(&mut h, x, list);
            let Some(now) = item_at(&h, host.item, x, over.y) else {
                failures.push(format!(
                    "{}: precondition — a row is published under the pointer after the wheel",
                    host.name
                ));
                continue;
            };
            if frame(&h, host.item, Some(&row(3))) == Some(now) {
                failures.push(format!("{}: precondition — the wheel moved the rows (row 3 is still under the pointer)", host.name));
                continue;
            }
            h.mouse_move(away());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let rest = column_of(&mut h, x, list);
            if let Err(e) = the_band_is(&lit_runs(&lit, &rest), now) {
                failures.push(format!(
                    "{}: after a wheel under a still pointer — {e}",
                    host.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b1] a wheel re-resolves the list row under a still pointer:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=ruling F2, one rule for every host whose pointer moves its cursor: a KEY-set highlight stays when the pointer leaves the rows (only a pointer-set one leaves with it) — Dropdown, Combobox (the keys reach an open list through the popup key route); precondition: the key lit a row
#[test]
fn a_key_set_highlight_stays_when_the_pointer_leaves() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster(12)
            .into_iter()
            .filter(|host| host.moves_cursor && host.name != "Menu")
        {
            let mut h = mount(&host, &PLAIN);
            let (Some(list), Some(item)) = (
                frame(&h, host.container, None),
                frame(&h, host.item, Some(&row(3))),
            ) else {
                failures.push(format!(
                    "{}: precondition — the list and its row 3 are published with frames",
                    host.name
                ));
                continue;
            };
            let x = sample_x(item, false);
            h.mouse_move(Point::new(x, item.origin.y + item.size.height * 0.5));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            h.mouse_move(away());
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let rest = column_of(&mut h, x, list);
            let _ = h.press_key(Key::ArrowDown);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let keyed = column_of(&mut h, x, list);
            if lit_runs(&keyed, &rest).is_empty() {
                failures.push(format!("{}: precondition — ArrowDown lit a row", host.name));
                continue;
            }
            h.mouse_move(Point::new(WIN.width - 8.0, 8.0));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let after = column_of(&mut h, x, list);
            if !lit_runs(&after, &keyed).is_empty() {
                failures.push(format!(
                    "{}: the key-set highlight changed when the pointer moved away: {:?}",
                    host.name,
                    lit_runs(&after, &keyed)
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b1 F2] a key-set highlight stays:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a press and its release are symmetric: the release resolves the item through its OWN hit path, so a bare click (press + release, no MouseMove before it) on an open popup list's row commits THAT row — Dropdown (the bound value), Combobox (the bound text); precondition: the row is published with a frame and the list is open
#[test]
fn a_bare_click_on_a_popup_row_commits_that_row() {
    on_main(|| {
        let mut failures = Vec::new();
        // Dropdown: the bound value.
        let picked = Signal::new(0usize);
        let host = Host {
            name: "Dropdown",
            build: {
                let picked = picked.clone();
                Rc::new(move || {
                    let mut d = dropdown(picked.clone()).accessibility_label("Choice");
                    for k in 0..12 {
                        d = d.option(k, row(k));
                    }
                    Box::new(d)
                })
            },
            open: |h| {
                h.click_label("Choice");
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            },
            container: AxRole::ListBox,
            item: AxRole::ListBoxOption,
            scrolls: true,
            moves_cursor: true,
        };
        let mut h = mount(&host, &PLAIN);
        match frame(&h, host.item, Some(&row(3))) {
            None => failures.push(
                "Dropdown: precondition — the open list publishes row 3 with a frame".to_string(),
            ),
            Some(item) => {
                let _ = h.click_at(Point::new(
                    item.origin.x + item.size.width * 0.5,
                    item.origin.y + item.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if picked.peek() != 3 {
                    failures.push(format!(
                        "Dropdown: a bare click on row 3 committed {} (want 3)",
                        picked.peek()
                    ));
                }
            }
        }
        // Combobox: the bound text.
        let text = Signal::new(String::new());
        let host = Host {
            name: "Combobox",
            build: {
                let text = text.clone();
                Rc::new(move || {
                    Box::new(
                        combobox::<String>(text.clone())
                            .options(Signal::new((0..12).map(row).collect()))
                            .option_label(|s: &String| s.clone())
                            .min_chars_to_open(0)
                            .accessibility_label("Find"),
                    )
                })
            },
            open: |h| {
                h.click_label("Find");
                {
                    let __w606_frame_count: u64 = 3;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            },
            container: AxRole::ListBox,
            item: AxRole::ListBoxOption,
            scrolls: true,
            moves_cursor: true,
        };
        let mut h = mount(&host, &PLAIN);
        match frame(&h, host.item, Some(&row(3))) {
            None => failures.push(
                "Combobox: precondition — the open list publishes row 3 with a frame".to_string(),
            ),
            Some(item) => {
                let _ = h.click_at(Point::new(
                    item.origin.x + item.size.width * 0.5,
                    item.origin.y + item.size.height * 0.5,
                ));
                {
                    let __w606_frame_count: u64 = 2;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
                if text.peek() != row(3) {
                    failures.push(format!(
                        "Combobox: a bare click on row 3 committed {:?} (want {:?})",
                        text.peek(),
                        row(3)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05b1] a bare click commits the popup row under it:\n{}",
            failures.join("\n")
        );
    });
}
