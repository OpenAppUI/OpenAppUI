//! **rule-stragglers — every stock line, border and thumb reads a ROLE-derived
//! ink, never a palette constant and never the inherited text ink.**
//!
//! `docs/build/style-axes/rule-stragglers.md`. Two inks, one criterion each
//! (written into both fns' rustdoc):
//!
//! * `defaults::rule(theme)` (`on_background` @ `RULE_ALPHA`) — separators and
//!   decorative / shadowed frames: the Toolbar edge rule and group separators,
//!   the GroupBox frame, the menu panel, the Dropdown / Combobox /
//!   CommandPalette popup panels and the palette's search divider.
//! * `defaults::border(theme)` (`on_background` @ `BORDER_ALPHA`) — a
//!   control's ONLY visible silhouette, so WCAG 1.4.11 applies: it clears 3:1
//!   against every ground in every stock theme. TextField frame, NumberField
//!   outline, Switch track, SplitButton pill, the Dropdown, MenuButton,
//!   DatePicker and TimePicker triggers, and the ColorWell swatch frames (the
//!   well, a preset swatch, the "No colour" swatch — a white swatch on a white
//!   page has nothing else).
//!
//! Plus the scroll thumbs (`defaults::scroll_thumb`, one ink for the
//! ScrollArea and every popup list; 3:1 over its track) and the CalendarView
//! selection / today fills (the `primary` role).
//!
//! Real mounts (a `Runtime` with a theme signal, real layout, real paint into
//! a recording `MockPainter`), popups opened through real input. Each site is
//! probed three ways:
//!
//! 1. the window's `on_background` moves AND the declaring host carries an
//!    unrelated `.color(..)` — the site takes the role's hue, not the host's;
//! 2. a `with_theme` scope moves `on_background` for the subtree only — the
//!    site takes the scope's hue;
//! 3. (borders, thumbs) every stock theme — the rendered silhouette clears
//!    3:1 against the background AND the surface.
//!
//! AP#18: reverting a site to its constant / its `fg @ alpha` re-REDs its row.

#![forbid(unsafe_code)]

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter};
use openapp_paint::Color;
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;

use openapp_style::{Dimension, Theme, ThemeSpec};
use openapp_widget::{Runtime, Sizable as _, Styled as _, Widget};
use openapp_widgets::{
    button, calendar_view, color_well, column, combobox, command_palette, container, date_picker,
    dropdown, group_box, menu_button, number_field, scroll_area, split_button, switch, text,
    text_field_bound, time_picker, toolbar, with_theme, ButtonVariant, CalendarDate, ScrollbarMode,
    Time,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, PaintCall};

const VIEW: Size = Size {
    width: 480.0,
    height: 360.0,
};

/// The unrelated ink a declaring host sets: chrome must never take it.
const HOST_INK: Color = Color::rgb(0x10, 0x20, 0xE0);
/// The window's moved `on_background` role.
const ROLE_INK: Color = Color::rgb(0x6B, 0x2A, 0x1A);
/// A `with_theme` scope's `on_background`.
const SCOPE_INK: Color = Color::rgb(0x1E, 0x5A, 0x3C);
/// The moved `primary` role (CalendarView).
const ROLE_PRIMARY: Color = Color::rgb(0x00, 0x7A, 0x6E);

fn rgb(c: Color) -> u32 {
    (u32::from(c.r()) << 16) | (u32::from(c.g()) << 8) | u32::from(c.b())
}

fn light_with_on_background(c: Color) -> Theme {
    let mut t = Theme::light();
    t.on_background = c;
    t
}

fn stock() -> Vec<(&'static str, Theme)> {
    vec![
        ("light", Theme::light()),
        ("dark", Theme::dark()),
        ("devtools_graphite", Theme::devtools_graphite()),
    ]
}

// ─── mount + input ──────────────────────────────────────────────────────────

fn tick(rt: &mut Runtime, events: &[UiEvent]) -> MockPainter {
    let mut p = MockPainter::default();
    rt.tick(events, VIEW, &mut p);
    p
}

fn short(type_name: &str) -> &str {
    let base = type_name.split('<').next().unwrap_or(type_name);
    base.rsplit("::").next().unwrap_or(base)
}

fn find_type(rt: &Runtime, type_name: &str) -> openapp_geo::Rect {
    let mut y = 2.0;
    while y < VIEW.height {
        let mut x = 2.0;
        while x < VIEW.width {
            if let Some(e) = rt
                .hit_chain(openapp_geo::space::Point::new(x, y))
                .into_iter()
                .find(|e| short(e.type_name) == type_name)
            {
                return e.bounds;
            }
            x += 6.0;
        }
        y += 6.0;
    }
    panic!("harness: no `{type_name}` found in the window");
}

/// A site's subtree plus how to open its popup (a no-op for in-tree chrome).
struct Built {
    widget: Box<dyn Widget>,
    open: Box<dyn Fn(&mut Runtime)>,
}

fn in_tree(widget: impl Widget + 'static) -> Built {
    Built {
        widget: Box::new(widget),
        open: Box::new(|_| {}),
    }
}

/// Mount `wrap(site)` under `theme`, open the site's popup, and return the
/// frames recorded while mounting and after opening — one painter per tick
/// (a damage repaint records only what it repaints).
fn render(
    theme: Theme,
    build: fn() -> Built,
    wrap: &dyn Fn(Box<dyn Widget>) -> Box<dyn Widget>,
) -> (Vec<MockPainter>, Vec<MockPainter>) {
    openapp_text::install_default_text_model_registry_factory();
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme));
    let open = std::cell::RefCell::new(None);
    let root = rt.scope_run(|| -> Box<dyn Widget> {
        let built = build();
        *open.borrow_mut() = Some(built.open);
        Box::new(column().child(wrap(built.widget)))
    });
    let (root, _) = rt.insert_dyn_scoped(root);
    rt.set_root(root);
    let mounted: Vec<MockPainter> = (0..3).map(|_| tick(&mut rt, &[])).collect();
    let open = open.borrow_mut().take().expect("built");
    open(&mut rt);
    let opened: Vec<MockPainter> = (0..4).map(|_| tick(&mut rt, &[])).collect();
    (mounted, opened)
}

/// A site's color in `theme` under `wrap`: an in-tree site's from the first
/// frame that paints it, a popup site's from the last frame's popup phase.
fn probe(
    theme: Theme,
    site: &Site,
    wrap: &dyn Fn(Box<dyn Widget>) -> Box<dyn Widget>,
) -> Option<Color> {
    let (mounted, opened) = render(theme, site.build, wrap);
    if site.popup {
        opened
            .iter()
            .rev()
            .find_map(|p| (site.pick)(&phase(p, true)))
    } else {
        mounted
            .iter()
            .chain(opened.iter())
            .find_map(|p| (site.pick)(&phase(p, false)))
    }
}

fn plain(w: Box<dyn Widget>) -> Box<dyn Widget> {
    w
}

fn host_inked(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(container().color(HOST_INK).body(w))
}

fn scoped(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(with_theme(
        ThemeSpec::light().with_on_background(SCOPE_INK),
        w,
    ))
}

// ─── picking a site's paint out of a frame ──────────────────────────────────

/// One frame's paint: its calls, and its sharp-cornered `stroke_rect` borders
/// (the recorder's side-channel), from the popup phase (after the
/// overlay-phase marker) when `overlay`, else all of it.
struct Phase<'a> {
    calls: Vec<&'a PaintCall>,
    sharp_strokes: Vec<(Rect, Color)>,
}

fn phase(p: &MockPainter, overlay: bool) -> Phase<'_> {
    let start = if overlay {
        match p
            .calls
            .iter()
            .position(|c| matches!(c, PaintCall::BeginOverlayPhase))
        {
            Some(i) => i + 1,
            None => p.calls.len(),
        }
    } else {
        0
    };
    Phase {
        calls: p.calls[start..].iter().collect(),
        sharp_strokes: p
            .stroke_rects
            .iter()
            .filter(|r| r.call_index >= start)
            .filter_map(|r| paint_solid_color(&r.paint).map(|c| (r.rect, c)))
            .collect(),
    }
}

/// Every stroked border: rounded (`StrokeRrect`) and sharp (`stroke_rect`).
fn strokes(ph: &Phase) -> Vec<(Rect, Color)> {
    ph.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::StrokeRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (*rect, col))
            }
            _ => None,
        })
        .chain(ph.sharp_strokes.iter().copied())
        .collect()
}

fn fills(ph: &Phase) -> Vec<(Rect, Color)> {
    ph.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. } => {
                paint_solid_color(paint).map(|col| (*rect, col))
            }
            _ => None,
        })
        .collect()
}

fn area(r: &Rect) -> f32 {
    r.size.width * r.size.height
}

/// The widget's silhouette: the LARGEST stroked border.
fn silhouette(ph: &Phase) -> Option<Color> {
    strokes(ph)
        .into_iter()
        .max_by(|a, b| area(&a.0).total_cmp(&area(&b.0)))
        .map(|(_, c)| c)
}

/// A horizontal rule: the widest 1 px-tall fill (the Toolbar's edge rule, the
/// palette's search divider).
fn horizontal_rule(ph: &Phase) -> Option<Color> {
    fills(ph)
        .into_iter()
        .filter(|(r, _)| r.size.height <= 1.01 && r.size.width > 20.0)
        .max_by(|a, b| a.0.size.width.total_cmp(&b.0.size.width))
        .map(|(_, c)| c)
}

/// A vertical rule: a 1 px-wide fill taller than it is wide.
fn vertical_rule(ph: &Phase) -> Option<Color> {
    fills(ph)
        .into_iter()
        .find(|(r, _)| r.size.width <= 1.01 && r.size.height > r.size.width)
        .map(|(_, c)| c)
}

/// The scroll bars of one frame: narrow, tall fills in paint order (the
/// ScrollArea paints its track, then the thumb). At least 2 px wide, so a
/// 1 px text caret is never mistaken for one.
fn bars(ph: &Phase) -> Vec<Color> {
    fills(ph)
        .into_iter()
        .filter(|(r, _)| (2.0..=12.01).contains(&r.size.width) && r.size.height >= 12.0)
        .map(|(_, c)| c)
        .collect()
}

/// A popup swatch frame: the first stroked border of a small square (a
/// ColorWell preset or "No colour" swatch, 20 px a side).
fn swatch_frame(ph: &Phase) -> Option<Color> {
    strokes(ph)
        .into_iter()
        .find(|(r, _)| {
            (r.size.width - r.size.height).abs() < 1.5 && (16.0..=24.0).contains(&r.size.width)
        })
        .map(|(_, c)| c)
}

/// A scroll thumb: the last scroll bar painted.
fn thumb(ph: &Phase) -> Option<Color> {
    bars(ph).last().copied()
}

// ─── the sites ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ink {
    /// `defaults::rule` — separators, decorative / shadowed frames.
    Rule,
    /// `defaults::border` — a control's only visible silhouette (≥ 3:1).
    Border,
    /// `defaults::scroll_thumb` — ≥ 3:1 over its track.
    Thumb,
}

struct Site {
    name: &'static str,
    ink: Ink,
    /// Whether the site is painted in a popup (the overlay phase).
    popup: bool,
    build: fn() -> Built,
    pick: fn(&Phase) -> Option<Color>,
}

fn menu() -> MenuDef {
    MenuDef::new(
        "Menu",
        vec![MenuItem::item(
            "One",
            None,
            "u48.fixture.crates.openapp-widgets.tests.p4_2.rule_stragglers_inks.rs:340",
            openapp_signals::Event::new(),
        )],
    )
}

fn many(n: u16) -> Vec<(u16, openapp_widget::MaybeSignal<String>)> {
    (0..n).map(|i| (i, format!("Option {i}").into())).collect()
}

fn sites() -> Vec<Site> {
    vec![
        Site {
            name: "Toolbar edge rule",
            ink: Ink::Rule,
            build: || in_tree(toolbar().child(button("A").variant(ButtonVariant::Toolbar))),
            popup: false,
            pick: horizontal_rule,
        },
        Site {
            name: "Toolbar group separator",
            ink: Ink::Rule,
            build: || {
                in_tree(
                    toolbar()
                        .child(button("A").variant(ButtonVariant::Toolbar))
                        .separator()
                        .child(button("B").variant(ButtonVariant::Toolbar)),
                )
            },
            popup: false,
            pick: vertical_rule,
        },
        Site {
            name: "GroupBox frame",
            ink: Ink::Rule,
            build: || in_tree(group_box("Group").body(text("inside"))),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "Menu panel (MenuButton popup)",
            ink: Ink::Rule,
            build: || Built {
                widget: Box::new(menu_button(menu())),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "MenuButton";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: silhouette,
        },
        Site {
            name: "Dropdown popup panel",
            ink: Ink::Rule,
            build: || Built {
                widget: Box::new(dropdown(Signal::new(0u16)).options(many(3))),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "Dropdown";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: silhouette,
        },
        Site {
            name: "Combobox popup panel",
            ink: Ink::Rule,
            build: || Built {
                widget: Box::new(
                    combobox::<String>(Signal::new(String::new()))
                        .options(Signal::new(vec!["Alpha".to_string(), "Beta".to_string()])),
                ),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "Combobox";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: silhouette,
        },
        Site {
            name: "CommandPalette panel",
            ink: Ink::Rule,
            build: || {
                let visible = Signal::new(false);
                let palette = command_palette::<String>(visible.clone())
                    .items(Signal::new(vec!["Alpha".to_string()]));
                Built {
                    widget: Box::new(palette),
                    open: Box::new(move |_| visible.set(true)),
                }
            },
            popup: true,
            pick: silhouette,
        },
        Site {
            name: "CommandPalette search divider",
            ink: Ink::Rule,
            build: || {
                let visible = Signal::new(false);
                let palette = command_palette::<String>(visible.clone())
                    .items(Signal::new(vec!["Alpha".to_string()]));
                Built {
                    widget: Box::new(palette),
                    open: Box::new(move |_| visible.set(true)),
                }
            },
            popup: true,
            pick: horizontal_rule,
        },
        Site {
            name: "TextField frame",
            ink: Ink::Border,
            build: || in_tree(text_field_bound(Signal::new("Field".to_string())).build()),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "NumberField outline",
            ink: Ink::Border,
            build: || in_tree(number_field(Signal::new(Some(3i32)))),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "Switch track (off)",
            ink: Ink::Border,
            build: || in_tree(switch(Signal::new(false))),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "SplitButton pill",
            ink: Ink::Border,
            build: || in_tree(split_button(Signal::new(false), menu())),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "MenuButton trigger",
            ink: Ink::Border,
            build: || in_tree(menu_button(menu())),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "DatePicker trigger",
            ink: Ink::Border,
            build: || {
                in_tree(date_picker(Signal::new(Some(CalendarDate {
                    year: 2026,
                    month: 9,
                    day: 19,
                }))))
            },
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "TimePicker trigger",
            ink: Ink::Border,
            build: || in_tree(time_picker(Signal::new(Time::from_hms(9, 30, 0)))),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "ColorWell swatch",
            ink: Ink::Border,
            build: || in_tree(color_well(Signal::new(Some(Color::rgb(0xFF, 0xFF, 0xFF))))),
            popup: false,
            pick: silhouette,
        },
        Site {
            name: "ColorWell preset swatch",
            ink: Ink::Border,
            build: || Built {
                widget: Box::new(
                    color_well(Signal::new(Some(Color::rgb(0xFF, 0xFF, 0xFF))))
                        .presets(vec![Color::rgb(0xFF, 0xFF, 0xFF)]),
                ),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "ColorWell";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: swatch_frame,
        },
        Site {
            name: "ColorWell \"No colour\" swatch",
            ink: Ink::Border,
            build: || Built {
                widget: Box::new(color_well(Signal::new(None))),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "ColorWell";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: swatch_frame,
        },
        Site {
            name: "Dropdown trigger",
            ink: Ink::Border,
            popup: false,
            build: || in_tree(dropdown(Signal::new(0u16)).options(many(3))),
            pick: silhouette,
        },
        Site {
            name: "ScrollArea thumb",
            ink: Ink::Thumb,
            build: || {
                let mut body = column();
                for i in 0..40 {
                    body = body.child(text(format!("Row {i}")));
                }
                in_tree(
                    container()
                        .height(Dimension::Px(120.0))
                        .body(scroll_area(body).show_scrollbar(ScrollbarMode::Always)),
                )
            },
            popup: false,
            pick: thumb,
        },
        Site {
            name: "Dropdown popup thumb",
            ink: Ink::Thumb,
            build: || Built {
                widget: Box::new(dropdown(Signal::new(0u16)).options(many(60))),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "Dropdown";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: thumb,
        },
        Site {
            name: "Combobox popup thumb",
            ink: Ink::Thumb,
            build: || Built {
                widget: Box::new(
                    combobox::<String>(Signal::new(String::new()))
                        .max_results(60)
                        .options(Signal::new(
                            (0..60).map(|i| format!("Option {i}")).collect::<Vec<_>>(),
                        )),
                ),
                open: Box::new(|rt| {
                    let __w606_input_0 = &mut *rt;
                    let __w606_input_1 = "Combobox";
                    let rt: &mut Runtime = __w606_input_0;
                    let type_name: &str = __w606_input_1;

                    let r = find_type(rt, type_name);
                    let p = openapp_geo::space::Point::new(
                        r.origin.x + (r.size.width / 2.0).min(16.0),
                        r.origin.y + (r.size.height / 2.0).min(8.0),
                    );
                    tick(
                        rt,
                        &[
                            openapp_platform::input_recipe::MouseMove {
                                pos: p,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseDown {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                                click_count: 1,
                            }
                            .build(),
                            openapp_platform::input_recipe::MouseUp {
                                pos: p,
                                button: MouseButton::Left,
                                modifiers: Modifiers::NONE,
                            }
                            .build(),
                        ],
                    );
                }),
            },
            popup: true,
            pick: thumb,
        },
        Site {
            name: "CommandPalette thumb",
            ink: Ink::Thumb,
            build: || {
                let visible = Signal::new(false);
                let palette = command_palette::<String>(visible.clone()).items(Signal::new(
                    (0..60).map(|i| format!("Command {i}")).collect::<Vec<_>>(),
                ));
                Built {
                    widget: Box::new(palette),
                    open: Box::new(move |_| visible.set(true)),
                }
            },
            popup: true,
            pick: thumb,
        },
    ]
}

fn verdict(what: &str, offenders: Vec<String>) {
    assert!(
        offenders.is_empty(),
        "{what}:\n  {}",
        offenders.join("\n  ")
    );
}

// ─── arms ───────────────────────────────────────────────────────────────────

/// The window's `on_background` moved, the declaring host inked with an
/// unrelated color: every site takes the ROLE's hue, and a rule site is
/// exactly `defaults::rule(theme)`.
#[test]
fn every_site_reads_the_role_not_the_inherited_ink() {
    on_main(|| {
        let theme = light_with_on_background(ROLE_INK);
        let rule = openapp_style::defaults::rule(&theme);
        let mut offenders = Vec::new();
        for site in sites() {
            match probe(theme.clone(), &site, &host_inked) {
                None => offenders.push(format!("{}: no such paint recorded", site.name)),
                Some(c) if site.ink == Ink::Rule && c != rule => offenders.push(format!(
                    "{}: {c:?} — the stock rule ink is defaults::rule(theme) = {rule:?}",
                    site.name
                )),
                Some(c) if rgb(c) != rgb(ROLE_INK) => offenders.push(format!(
                    "{}: rgb #{:06X} — must be the on_background role #{:06X} \
                     (the host's inherited ink is #{:06X})",
                    site.name,
                    rgb(c),
                    rgb(ROLE_INK),
                    rgb(HOST_INK)
                )),
                Some(_) => {}
            }
        }
        verdict("rule-stragglers: chrome reads the role", offenders);
    });
}

/// A `with_theme` scope moves `on_background` for its subtree only: every
/// site inside it takes the SCOPE's hue.
#[test]
fn every_site_follows_a_with_theme_scope() {
    on_main(|| {
        let mut offenders = Vec::new();
        for site in sites() {
            match probe(Theme::light(), &site, &scoped) {
                None => offenders.push(format!("{}: no such paint recorded", site.name)),
                Some(c) if rgb(c) != rgb(SCOPE_INK) => offenders.push(format!(
                    "{}: rgb #{:06X} — must be the scope's on_background #{:06X}",
                    site.name,
                    rgb(c),
                    rgb(SCOPE_INK)
                )),
                Some(_) => {}
            }
        }
        verdict(
            "rule-stragglers: chrome follows a with_theme scope",
            offenders,
        );
    });
}

/// `src` over `ground`, per sRGB channel (the painter's blend).
fn over(src: Color, ground: Color) -> Color {
    let a = f32::from(src.a()) / 255.0;
    let ch = |s: u8, g: u8| (f32::from(s) * a + f32::from(g) * (1.0 - a)).round() as u8;
    Color::rgb(
        ch(src.r(), ground.r()),
        ch(src.g(), ground.g()),
        ch(src.b(), ground.b()),
    )
}

/// WCAG 1.4.11: a control's only silhouette, and a scroll thumb, clear 3:1
/// against the background AND the surface in every stock theme. A thumb is
/// measured over its track too (the ScrollArea paints one under it).
#[test]
fn borders_and_thumbs_clear_3_to_1_in_every_stock_theme() {
    on_main(|| {
        let mut offenders = Vec::new();
        for (theme_name, theme) in stock() {
            for site in sites().into_iter().filter(|s| s.ink != Ink::Rule) {
                let Some(c) = probe(theme.clone(), &site, &plain) else {
                    offenders.push(format!(
                        "{theme_name}: {}: no such paint recorded",
                        site.name
                    ));
                    continue;
                };
                for (ground_name, ground) in
                    [("background", theme.background), ("surface", theme.surface)]
                {
                    let ratio = (over(c, ground)).contrast_against(ground);
                    if ratio < 3.0 {
                        offenders.push(format!(
                            "{theme_name}: {} ({c:?}) on the {ground_name} is {ratio:.2}:1 (< 3)",
                            site.name
                        ));
                    }
                }
            }
        }
        verdict("rule-stragglers: silhouettes below 3:1", offenders);
    });
}

/// The ScrollArea thumb against the track it is painted over.
#[test]
fn the_scroll_area_thumb_clears_3_to_1_over_its_track() {
    on_main(|| {
        let mut offenders = Vec::new();
        let site = sites()
            .into_iter()
            .find(|s| s.name == "ScrollArea thumb")
            .expect("site");
        for (theme_name, theme) in stock() {
            let (mounted, _) = render(theme.clone(), site.build, &plain);
            let bars = mounted
                .iter()
                .map(|p| bars(&phase(p, false)))
                .find(|b| b.len() >= 2)
                .unwrap_or_default();
            let [.., track, thumb] = bars[..] else {
                offenders.push(format!("{theme_name}: no track + thumb pair in {bars:?}"));
                continue;
            };
            for (ground_name, ground) in
                [("background", theme.background), ("surface", theme.surface)]
            {
                let base = over(track, ground);
                let ratio = (over(thumb, base)).contrast_against(base);
                if ratio < 3.0 {
                    offenders.push(format!(
                        "{theme_name}: thumb {thumb:?} over the track {track:?} on the \
                         {ground_name} is {ratio:.2}:1 (< 3)"
                    ));
                }
            }
        }
        verdict("rule-stragglers: thumb over track below 3:1", offenders);
    });
}

/// CalendarView marks the selected day and today with the `primary` role —
/// never the inherited ink.
#[test]
fn calendar_selection_and_today_read_the_primary_role() {
    on_main(|| {
        let mut theme = Theme::light();
        theme.primary = ROLE_PRIMARY;
        // A fixed selected day; when the visible month also holds the real
        // today, its wash is painted too and must read the role as well.
        let (mounted, _) = render(
            theme,
            || {
                in_tree(calendar_view(Signal::new(CalendarDate {
                    year: 2026,
                    month: 9,
                    day: 19,
                })))
            },
            &host_inked,
        );
        let all: Vec<(Rect, Color)> = mounted
            .iter()
            .flat_map(|p| fills(&phase(p, false)))
            .collect();
        let hued: Vec<Color> = all
            .iter()
            .map(|(_, c)| *c)
            .filter(|c| rgb(*c) == rgb(ROLE_PRIMARY))
            .collect();
        let host: Vec<Color> = all
            .iter()
            .map(|(_, c)| *c)
            .filter(|c| rgb(*c) == rgb(HOST_INK))
            .collect();
        assert!(
            !hued.is_empty() && host.is_empty(),
            "the selected-day / today fills must read `primary` (#{:06X}), never the \
             host's inherited ink (#{:06X}); fills = {all:?}",
            rgb(ROLE_PRIMARY),
            rgb(HOST_INK)
        );
    });
}
