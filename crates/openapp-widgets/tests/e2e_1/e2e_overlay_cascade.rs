//! ===========================================================================
//! **overlay-cascade — an overlay inherits from the node that DECLARED it.**
//! ===========================================================================
//!
//! An overlay (modal, popup / menu, tooltip, find bar, grid cell editor) is
//! window-rooted for GEOMETRY and STACKING only. Its style cascade — every
//! inherited `Styled` property AND the `with_theme` scope — starts from the
//! declaring node's computed style, exactly like any other child
//! (`docs/build/style-axes/modal-cascade.md`, gate rulings 2026-09-18). The
//! declaring node per kind: a modal's arena parent, a popup's mount site (the
//! widget whose handler / declaration mounted it), a tooltip's owner, the grid
//! editor's host, the find bar's host.
//!
//! Every probe mounts a real `Runtime`, opens the overlay through its public
//! trigger (click, key, hover dwell, visibility signal), and reads the overlay's
//! OWN label (a text only the overlay paints) from the recording painter's
//! paragraph keys — the exact text / family / size / ink the label was shaped
//! with. The matrix, per overlay kind:
//!
//! 1. **inherited property** — a declaring-site `text_transform(Uppercase)`
//!    reaches labels; data editors preserve casing and inherit a declared family;
//! 2. **theme scope** — a declaring-site `with_theme` (brand B roles + a 1.5×
//!    type ramp) reaches the label: its ink is a brand-B role, never brand A,
//!    and it is shaped larger than under the window theme;
//! 3. **measure == paint** — under that scope, the painted label lies inside
//!    the box the overlay's layout measured for it (a measure pass rooted
//!    anywhere else would size the box for the window-theme text);
//! 4. **reactive** — flipping a declaring-site `text_transform` signal while the
//!    overlay is open requests a frame and re-shapes labels; data editors preserve
//!    casing while a parallel font-family signal changes their shaping;
//! 5. **control** — declared with no decoration, the overlay paints the window
//!    brand, lower-case (the probe finds the label at all).
//!
//! Plus the modal-only table over EVERY inherited `Styled` property (the card's
//! one table-driven witness), each gated on an in-tree control label that the
//! property demonstrably moves.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::time::Duration;

use openapp_geo::{Point, Rect, Size};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_paint::test_support::mock::{MockPainter, ParagraphRecord};
use openapp_paint::Color;
use openapp_platform::{Key, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{
    FontStyle, FontWeight, TextAlign, TextDecoration, TextTransform, Theme, ThemeSpec,
};
use openapp_text::EditHistory;
use openapp_widget::{popup_when, Runtime, Styled, Widget, WidgetApp};
#[path = "../support/mounted_app.rs"]
mod mounted_app;
use mounted_app::MountedApp;
use openapp_widgets::{
    button, column, command_palette, container, dropdown, menu_button, modal_dialog, spacer_of,
    text, text_field, with_theme, Container, SheetView, TooltipOverlay,
};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 900.0,
    height: 640.0,
};

// ─────────────────────────────────────────────────────────────────────────────
// BRANDS — window brand A, scope brand B (every role a distinct sentinel; B
// also scales the whole type ramp so a scoped label is shaped LARGER).
// ─────────────────────────────────────────────────────────────────────────────

fn brand_a() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x13, 0x57, 0x9B);
    t.secondary = Color::rgb(0x24, 0x68, 0xAC);
    t.background = Color::rgb(0x35, 0x79, 0xBD);
    t.surface = Color::rgb(0x46, 0x8A, 0xCE);
    t.on_primary = Color::rgb(0x57, 0x9B, 0xDF);
    t.on_background = Color::rgb(0x68, 0xAC, 0xF0);
    t.error = Color::rgb(0x79, 0xBD, 0x01);
    // Card `w3-03`: a highlighted popup row is the SELECTION pair, so its label
    // inks `on_selection` — both roles carry sentinels too, as does the muted
    // ink a secondary label reads.
    t.selection = Color::rgb(0x8A, 0x1E, 0x62);
    t.on_selection = Color::rgb(0x9B, 0x2F, 0x73);
    // A secondary label (the FindBar's match counter) is THE muted ink.
    t.on_background_muted = Color::rgb(0xAC, 0x40, 0x84);
    t
}

fn brand_b() -> Theme {
    let mut t = Theme::light();
    t.primary = Color::rgb(0x9B, 0x13, 0x57);
    t.secondary = Color::rgb(0xAC, 0x24, 0x68);
    t.background = Color::rgb(0xBD, 0x35, 0x79);
    t.surface = Color::rgb(0xCE, 0x46, 0x8A);
    t.on_primary = Color::rgb(0xDF, 0x57, 0x9B);
    t.on_background = Color::rgb(0xF0, 0x68, 0xAC);
    t.error = Color::rgb(0x01, 0x79, 0xBD);
    t.selection = Color::rgb(0x62, 0x8A, 0x1E);
    t.on_selection = Color::rgb(0x73, 0x9B, 0x2F);
    t.on_background_muted = Color::rgb(0x84, 0xAC, 0x40);
    let s = &mut t.type_scale;
    s.caption *= 1.5;
    s.small *= 1.5;
    s.body *= 1.5;
    s.title *= 1.5;
    s.heading *= 1.5;
    t
}

fn role_rgb(t: &Theme) -> BTreeSet<u32> {
    [
        t.primary,
        t.secondary,
        t.background,
        t.surface,
        t.on_primary,
        t.on_background,
        t.error,
        t.selection,
        t.on_selection,
        t.on_background_muted,
    ]
    .into_iter()
    .map(rgb)
    .collect()
}

fn rgb(c: Color) -> u32 {
    (u32::from(c.r()) << 16) | (u32::from(c.g()) << 8) | u32::from(c.b())
}

/// The RGB of a paragraph key's packed `rgba` ink (alpha dropped: placeholders
/// and dimmed labels carry a role at reduced alpha).
fn ink_rgb(rgba: u32) -> u32 {
    rgba >> 8
}

// ─────────────────────────────────────────────────────────────────────────────
// THE OVERLAY KINDS — each declares its overlay inside the declaring subtree
// and opens it through the public trigger.
// ─────────────────────────────────────────────────────────────────────────────

type OpenOverlay = dyn Fn(&mut Runtime) -> Option<MockPainter>;

/// A declaring subtree plus the action that opens its overlay.
struct Built {
    widget: Box<dyn Widget>,
    open: Box<OpenOverlay>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextSemantics {
    Label,
    Data,
}

struct Kind {
    /// Data editors preserve casing; their other typography still inherits.
    text_semantics: TextSemantics,
    name: &'static str,
    /// A text ONLY the overlay paints, in its natural casing (never all
    /// upper-case, so an inherited `Uppercase` transform is visible in the
    /// shaped key).
    label: &'static str,
    /// Whether the harness can compare the overlay's measured box with its
    /// painted label (false for a fixed-geometry bar, a pinned cell editor and
    /// the paint-measured tooltip bubble).
    measured: bool,
    /// The overlay deliberately takes its HOST's type SIZE (the grid cell
    /// editor is sized like the committed cell it edits: the sheet's font
    /// source, not the type ramp), so the scope arm compares its size with the
    /// host's own in-tree label. Other typography and scoped ink still inherit;
    /// case transformation follows the explicit label/data semantics above.
    host_typography: bool,
    build: fn() -> Built,
    /// App-level scoped presenter installation before the first layout.
    setup: fn(WidgetApp) -> WidgetApp,
}

fn no_setup(app: WidgetApp) -> WidgetApp {
    app
}

fn kinds() -> Vec<Kind> {
    vec![
        Kind {
            name: "ModalDialog",
            label: "ovmodal",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || Built {
                widget: Box::new(modal_dialog(Signal::new(true), text("ovmodal"))),
                open: Box::new(|_| None),
            },
            setup: no_setup,
        },
        Kind {
            name: "Dropdown (directional popup)",
            label: "ovlist",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || Built {
                widget: Box::new(
                    dropdown(Signal::new(0u8))
                        .option(0u8, "pick")
                        .option(1u8, "ovlist"),
                ),
                open: Box::new(|rt| {
                    {
                        let __w606_input_0 = &mut *rt;
                        let __w606_input_1 = "Dropdown";
                        let rt: &mut Runtime = __w606_input_0;
                        let type_name: &str = __w606_input_1;

                        let r = find_type(rt, type_name);
                        // A sheet's first cell sits under its headers: click well inside the grid.
                        let p = if type_name == "SheetView" {
                            openapp_geo::space::Point::new(r.origin.x + 80.0, r.origin.y + 40.0)
                        } else {
                            // Near the leading top corner: a declaring container may STRETCH the
                            // widget, while its trigger / field stays at its natural top-left.
                            openapp_geo::space::Point::new(
                                r.origin.x + (r.size.width / 2.0).min(16.0),
                                r.origin.y + (r.size.height / 2.0).min(8.0),
                            )
                        };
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
                    };
                    None
                }),
            },
            setup: no_setup,
        },
        Kind {
            name: "MenuButton (menu popup)",
            label: "ovmenu",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || Built {
                widget: Box::new(menu_button(MenuDef::new(
                    "File",
                    vec![MenuItem::item(
                        "ovmenu",
                        None,
                        "u48.fixture.crates.openapp-widgets.tests.e2e_1.e2e_overlay_cascade.rs:263",
                        openapp_signals::Event::new(),
                    )],
                ))),
                open: Box::new(|rt| {
                    {
                        let __w606_input_0 = &mut *rt;
                        let __w606_input_1 = "MenuButton";
                        let rt: &mut Runtime = __w606_input_0;
                        let type_name: &str = __w606_input_1;

                        let r = find_type(rt, type_name);
                        // A sheet's first cell sits under its headers: click well inside the grid.
                        let p = if type_name == "SheetView" {
                            openapp_geo::space::Point::new(r.origin.x + 80.0, r.origin.y + 40.0)
                        } else {
                            // Near the leading top corner: a declaring container may STRETCH the
                            // widget, while its trigger / field stays at its natural top-left.
                            openapp_geo::space::Point::new(
                                r.origin.x + (r.size.width / 2.0).min(16.0),
                                r.origin.y + (r.size.height / 2.0).min(8.0),
                            )
                        };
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
                    };
                    None
                }),
            },
            setup: no_setup,
        },
        Kind {
            name: "CommandPalette (at-point popup, direct mount)",
            label: "ovcmd",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || {
                let visible = Signal::new(false);
                let palette = command_palette::<String>(visible.clone())
                    .items(Signal::new(vec!["ovcmd".to_string()]));
                Built {
                    widget: Box::new(palette),
                    open: Box::new(move |_| {
                        visible.set(true);
                        None
                    }),
                }
            },
            setup: no_setup,
        },
        Kind {
            name: "popup_when (declarative popup)",
            label: "ovwhen",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || {
                let open = Signal::new(false);
                Built {
                    widget: Box::new(popup_when(open.clone(), || text("ovwhen"))),
                    open: Box::new(move |_| {
                        open.set(true);
                        None
                    }),
                }
            },
            setup: no_setup,
        },
        Kind {
            name: "Tooltip (owner)",
            label: "ovtip",
            measured: false,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || Built {
                widget: Box::new(button("Hover").tooltip("ovtip")),
                open: Box::new(|rt| Some(hover_dwell(rt, "Button"))),
            },
            setup: |app| {
                let detached_app = app;
                let receiving_window = detached_app.primary_window();
                detached_app.with_detached(
                    receiving_window,
                    openapp_widget::OverlayOrigin::Window,
                    TooltipOverlay::new,
                )
            },
        },
        Kind {
            name: "FindBar (host)",
            label: "Find",
            measured: false,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || Built {
                widget: Box::new(
                    text_field(EditHistory::new(openapp_text::GapBuffer::from(
                        "hello".to_string(),
                    )))
                    .build(),
                ),
                open: Box::new(|rt| {
                    {
                        let __w606_input_0 = &mut *rt;
                        let __w606_input_1 = "TextField";
                        let rt: &mut Runtime = __w606_input_0;
                        let type_name: &str = __w606_input_1;

                        let r = find_type(rt, type_name);
                        // A sheet's first cell sits under its headers: click well inside the grid.
                        let p = if type_name == "SheetView" {
                            openapp_geo::space::Point::new(r.origin.x + 80.0, r.origin.y + 40.0)
                        } else {
                            // Near the leading top corner: a declaring container may STRETCH the
                            // widget, while its trigger / field stays at its natural top-left.
                            openapp_geo::space::Point::new(
                                r.origin.x + (r.size.width / 2.0).min(16.0),
                                r.origin.y + (r.size.height / 2.0).min(8.0),
                            )
                        };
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
                    };
                    let _ = rt.dispatch_event(
                        &openapp_platform::input_recipe::KeyDown {
                            key: Key::Character("f".to_string()),
                            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                            repeat: false,
                        }
                        .build(),
                    );
                    assert!(
                        rt.find_bar_mut().is_some(),
                        "harness: Cmd+F must surface the find bar"
                    );
                    None
                }),
            },
            setup: no_setup,
        },
        Kind {
            name: "Grid cell editor (host)",
            label: "ovcell",
            measured: false,
            host_typography: true,
            text_semantics: TextSemantics::Data,
            build: || {
                let m = SparseGridModel::new();
                m.set_cell(
                    CellAddr::new(0, 0),
                    CellContent::Value(CellValue::Text("ovcell".into())),
                );
                Built {
                    widget: Box::new(
                        SheetView::new(m)
                            .row_axis(openapp_grid::engine::AxisMetrics::new(3, 50.0))
                            .col_axis(openapp_grid::engine::AxisMetrics::new(3, 160.0)),
                    ),
                    open: Box::new(|rt| {
                        {
                            let __w606_input_0 = &mut *rt;
                            let __w606_input_1 = "SheetView";
                            let rt: &mut Runtime = __w606_input_0;
                            let type_name: &str = __w606_input_1;

                            let r = find_type(rt, type_name);
                            // A sheet's first cell sits under its headers: click well inside the grid.
                            let p = if type_name == "SheetView" {
                                openapp_geo::space::Point::new(r.origin.x + 80.0, r.origin.y + 40.0)
                            } else {
                                // Near the leading top corner: a declaring container may STRETCH the
                                // widget, while its trigger / field stays at its natural top-left.
                                openapp_geo::space::Point::new(
                                    r.origin.x + (r.size.width / 2.0).min(16.0),
                                    r.origin.y + (r.size.height / 2.0).min(8.0),
                                )
                            };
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
                        };
                        tick(
                            rt,
                            &[{
                                let __w606_input_0 = Key::F2;
                                let k: Key = __w606_input_0;
                                openapp_platform::input_recipe::KeyDown {
                                    key: k,
                                    modifiers: Modifiers::NONE,
                                    repeat: false,
                                }
                                .build()
                            }],
                        );
                        assert_eq!(
                            rt.grid_editor_mount_count(),
                            1,
                            "harness: F2 must mount the in-cell editor"
                        );
                        None
                    }),
                }
            },
            setup: no_setup,
        },
    ]
}

// ─────────────────────────────────────────────────────────────────────────────
// INPUT + MOUNT
// ─────────────────────────────────────────────────────────────────────────────

fn tick(rt: &mut Runtime, events: &[UiEvent]) -> MockPainter {
    let mut p = MockPainter::default();
    rt.tick(events, VIEW, &mut p);
    p
}

fn short(type_name: &str) -> &str {
    let base = type_name.split('<').next().unwrap_or(type_name);
    base.rsplit("::").next().unwrap_or(base)
}

/// The window-local bounds of the first widget of `type_name` a hit-test grid
/// finds (in-tree widgets only exist at a unique place in these probes).
fn find_type(rt: &Runtime, type_name: &str) -> Rect {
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

fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

thread_local! {
    /// This test's injected clock (card w6-06a: the one clock owner). It drives
    /// raw runtimes, not a harness, and only moves forward; it stays installed
    /// (sticky) and hands the thread's clock back when the worker thread ends.
    static CLOCK: openapp_platform::clock_scope::ClockOwner =
        openapp_platform::clock_scope::ClockOwner::new();
}

/// Settle the pointer on the owner and advance the injected clock past the
/// tooltip dwell (bare ticks advance no time).
fn hover_dwell(rt: &mut Runtime, type_name: &str) -> MockPainter {
    let p = center(find_type(rt, type_name));
    CLOCK.with(openapp_platform::clock_scope::ClockOwner::install);
    tick(
        rt,
        &[openapp_platform::input_recipe::MouseMove {
            pos: p,
            modifiers: Modifiers::NONE,
        }
        .build()],
    );
    assert!(
        rt.interval_registry_has_armed_for_test(),
        "hover arms a real mounted dwell timer"
    );
    let now = CLOCK.with(|clock| clock.advance(Duration::from_secs(2)));
    // Raw Runtime::tick is not the host timer driver. Match Headless::advance
    // and the mounted-tooltip fixture before drawing the actual expiry frame.
    assert!(
        rt.advance_intervals_at(now).0,
        "the real mounted dwell deadline fires"
    );
    tick(rt, &[])
}

/// Mount `decl(kind subtree)` under the window brand A, open the overlay, and
/// return the runtime (open) plus the recording of the settled open frames.
fn mount_open(
    kind: &Kind,
    decl: &dyn Fn(Box<dyn Widget>) -> Box<dyn Widget>,
) -> (MountedApp, MockPainter) {
    let (rt, _host, open) = mount_open_with_host(kind, decl);
    (rt, open)
}

/// [`mount_open`], also returning the recording of the settled frames BEFORE
/// the overlay opened (the host's own in-tree paint).
fn mount_open_with_host(
    kind: &Kind,
    decl: &dyn Fn(Box<dyn Widget>) -> Box<dyn Widget>,
) -> (MountedApp, MockPainter, MockPainter) {
    let open = std::cell::RefCell::new(None);
    let app = WidgetApp::new_once(|| {
        let built = (kind.build)();
        *open.borrow_mut() = Some(built.open);
        WidgetApp::root(column().child(spacer_of(8.0)).child(decl(built.widget)))
    })
    .theme(Signal::new(brand_a()))
    // w5-148: the find bar is a WINDOW capability, installed on the app.
    .with_find_bar(openapp_widgets::find_bar_surface);
    let mut rt = MountedApp((kind.setup)(app));
    let mut host = MockPainter::default();
    for _ in 0..3 {
        rt.tick(&[], VIEW, &mut host);
    }
    let open = open.borrow_mut().take().expect("built");
    // Preserve an opener's actual transition frame: a successfully served
    // tooltip is allowed to produce zero drawing in all following idle frames.
    let mut rec = open(&mut rt).unwrap_or_default();
    for _ in 0..4 {
        rt.tick(&[], VIEW, &mut rec);
    }
    (rt, host, rec)
}

/// Labels apply the declared transform; data editors preserve the source text.
fn expected_text(kind: &Kind, want_upper: bool) -> String {
    if want_upper && kind.text_semantics == TextSemantics::Label {
        kind.label.to_uppercase()
    } else {
        kind.label.to_string()
    }
}

/// The LAST paragraph shaped from `label` (any case) — overlays paint after
/// the tree, so the last record is the overlay's.
fn label_record<'a>(p: &'a MockPainter, label: &str) -> Option<&'a ParagraphRecord> {
    p.paragraph_records.iter().rev().find(|r| {
        r.cache_key
            .as_ref()
            .is_some_and(|k| k.paragraph_inputs_for_test().0.eq_ignore_ascii_case(label))
    })
}

/// `(text, size centi-px, ink rgba)` of the overlay's label.
fn label_inputs(p: &MockPainter, kind: &Kind) -> (String, u32, u32) {
    let rec = label_record(p, kind.label).unwrap_or_else(|| {
        panic!(
            "harness: {} never painted its label {:?} — the overlay did not open",
            kind.name, kind.label
        )
    });
    let (t, _, size, ink) = rec.cache_key.as_ref().unwrap().paragraph_inputs_for_test();
    (t.to_string(), size, ink)
}

fn label_family(p: &MockPainter, kind: &Kind) -> String {
    label_record(p, kind.label)
        .expect("opened overlay label")
        .cache_key
        .as_ref()
        .expect("shaped label key")
        .paragraph_inputs_for_test()
        .1
        .to_string()
}

fn plain(w: Box<dyn Widget>) -> Box<dyn Widget> {
    w
}

fn uppercase(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(container().text_transform(TextTransform::Uppercase).body(w))
}

fn scoped(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(with_theme(ThemeSpec::from_roles(brand_b(), false), w))
}

fn run_all<T: Send + 'static>(f: fn(&Kind) -> T) -> Vec<(&'static str, T)> {
    on_main(move || {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        kinds().iter().map(|k| (k.name, f(k))).collect()
    })
}

fn verdict(what: &str, offenders: Vec<String>) {
    assert!(
        offenders.is_empty(),
        "{} overlay kind(s) — {what}:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// THE MATRIX
// ─────────────────────────────────────────────────────────────────────────────

/// Control: declared with no decoration, every overlay paints its label in the
/// window brand, lower-case — so the probe finds each label, and brand B / an
/// upper-case label can only come from the declaring site.
#[test]
fn control_undecorated_overlays_paint_the_window_brand() {
    let a = role_rgb(&brand_a());
    let rows = run_all(|k| {
        let (_rt, p) = mount_open(k, &plain);
        (k.label, label_inputs(&p, k))
    });
    let mut offenders = Vec::new();
    for (name, (label, (t, _, ink))) in &rows {
        if t != label {
            offenders.push(format!(
                "{name}: label shaped as {t:?}, not {label:?}, with no declaring transform"
            ));
        }
        if !a.contains(&ink_rgb(*ink)) {
            offenders.push(format!(
                "{name}: label ink #{:06X} is not a window-brand role",
                ink_rgb(*ink)
            ));
        }
    }
    verdict("control", offenders);
}

/// Arm 1 — declaring-site inheritance follows label/data semantics. Data
/// editors preserve casing and must still inherit the declared font family.
#[test]
fn a_declaring_text_transform_reaches_the_overlay_label() {
    let rows = run_all(|k| {
        let declare = |w: Box<dyn Widget>| -> Box<dyn Widget> {
            let w = if k.text_semantics == TextSemantics::Data {
                Box::new(container().font_family("Georgia").body(w)) as Box<dyn Widget>
            } else {
                w
            };
            uppercase(w)
        };
        let (_rt, p) = mount_open(k, &declare);
        (
            expected_text(k, true),
            label_inputs(&p, k).0,
            (k.text_semantics == TextSemantics::Data).then(|| label_family(&p, k)),
        )
    });
    let mut offenders = Vec::new();
    for (name, (want, actual, data_family)) in rows {
        if actual != want {
            offenders.push(format!("{name}: declaring Uppercase should shape {want:?} under its label/data policy, got {actual:?}"));
        }
        if data_family.is_some_and(|family| family != "Georgia") {
            offenders.push(format!(
                "{name}: preserving data casing must not drop inherited font family"
            ));
        }
    }
    verdict(
        "violate declaring-site inheritance or data casing",
        offenders,
    );
}

/// Arm 2 — a `with_theme` scope around the declaring site reaches the overlay:
/// brand-B ink (never brand A) and the scope's larger type ramp.
#[test]
fn a_declaring_with_theme_scope_reaches_the_overlay_label() {
    let a = role_rgb(&brand_a());
    let b = role_rgb(&brand_b());
    let rows = run_all(|k| {
        let (_rt, base) = mount_open(k, &plain);
        let (_rt, host, p) = mount_open_with_host(k, &scoped);
        // A host-typography overlay is sized like its host under the scope.
        let host_size = k.host_typography.then(|| {
            label_record(&host, k.label)
                .and_then(|r| r.cache_key.as_ref())
                .map(|key| key.paragraph_inputs_for_test().2)
                .expect("harness: host label")
        });
        (label_inputs(&base, k), label_inputs(&p, k), host_size)
    });
    let mut offenders = Vec::new();
    for (name, ((_, base_size, _), (_, size, ink), host_size)) in &rows {
        let ink = ink_rgb(*ink);
        if a.contains(&ink) || !b.contains(&ink) {
            offenders.push(format!(
                "{name}: label ink #{ink:06X} under a brand-B scope at the declaring \
                 site is {} — the scope never reaches the overlay",
                if a.contains(&ink) {
                    "the WINDOW brand"
                } else {
                    "not a brand-B role"
                }
            ));
        }
        if let Some(host_size) = host_size {
            if size != host_size {
                offenders.push(format!(
                    "{name}: label shaped at {:.2}px under the scope, its host's own \
                     label at {:.2}px — the overlay is not shaped like its host",
                    *size as f32 / 100.0,
                    *host_size as f32 / 100.0
                ));
            }
        } else if size <= base_size {
            offenders.push(format!(
                "{name}: label shaped at {:.2}px under a 1.5× type-ramp scope, \
                 {:.2}px under the window theme — the scope's ramp never reaches it",
                *size as f32 / 100.0,
                *base_size as f32 / 100.0
            ));
        }
    }
    verdict("ignore the declaring site's theme scope", offenders);
}

/// Arm 3 — measure == paint: under the scope's larger ramp the painted label
/// lies inside the box the overlay's layout measured for it.
#[test]
fn an_overlay_measures_with_the_style_it_paints_with() {
    let rows = run_all(|k| {
        if !k.measured {
            return None;
        }
        let (rt, p) = mount_open(k, &scoped);
        let rec = label_record(&p, k.label)?.clone();
        let painted = openapp_geo::space::Rect {
            origin: rec.origin,
            size: rec.intrinsic_size,
        };
        let owner = rt
            .hit_chain(Point::new(
                painted.origin.x + painted.size.width * 0.5,
                painted.origin.y + painted.size.height * 0.5,
            ))
            .into_iter()
            .map(|e| e.bounds)
            .min_by(|l, r| {
                (l.size.width * l.size.height).total_cmp(&(r.size.width * r.size.height))
            });
        Some((painted, owner))
    });
    let mut offenders = Vec::new();
    for (name, row) in &rows {
        let Some((painted, owner)) = row else {
            continue;
        };
        let Some(owner) = owner else {
            offenders.push(format!(
                "{name}: nothing is hit-testable under the painted label {painted:?}"
            ));
            continue;
        };
        let e = 0.51;
        let inside = painted.origin.x >= owner.origin.x - e
            && painted.origin.y >= owner.origin.y - e
            && painted.origin.x + painted.size.width <= owner.origin.x + owner.size.width + e
            && painted.origin.y + painted.size.height <= owner.origin.y + owner.size.height + e;
        if !inside {
            offenders.push(format!(
                "{name}: the label paints at {painted:?} but its measured box is \
                 {owner:?} — measure and paint resolve different cascade roots"
            ));
        }
    }
    verdict("measure and paint disagree", offenders);
}

/// Arm 4 — reactive: flipping a declaring-site signal while the overlay is
/// OPEN requests a frame and re-shapes the open overlay's label.
#[test]
fn a_declaring_signal_change_restyles_the_open_overlay() {
    let rows = run_all(|k| {
        let transform = Signal::new(TextTransform::None);
        let t = transform.clone();
        let family = Signal::new("Courier".to_string());
        let f = family.clone();
        let data = k.text_semantics == TextSemantics::Data;
        let decl = move |w: Box<dyn Widget>| -> Box<dyn Widget> {
            let c = container().text_transform(t.clone());
            let c = if data { c.font_family(f.clone()) } else { c };
            Box::new(c.body(w))
        };
        let want_after = expected_text(k, true);
        let (mut rt, before) = mount_open(k, &decl);
        let before_family = data.then(|| label_family(&before, k));
        let before = label_inputs(&before, k).0;
        transform.set(TextTransform::Uppercase);
        if data {
            family.set("Georgia".to_string());
        }
        SignalRuntime::flush();
        // `needs_redraw`'s caller contract: fold the just-written signals'
        // dirt into this window first (what `WidgetApp::window_needs_redraw`
        // does before asking).
        rt.apply_pending_signal_dirty();
        let requested = rt.needs_redraw();
        let mut after = MockPainter::default();
        for _ in 0..3 {
            rt.tick(&[], VIEW, &mut after);
        }
        let families = before_family.map(|before| (before, label_family(&after, k)));
        (
            k.label,
            before,
            requested,
            label_inputs(&after, k).0,
            want_after,
            families,
        )
    });
    let mut offenders = Vec::new();
    for (name, (label, before, requested, after, want_after, families)) in &rows {
        if before != label {
            offenders.push(format!(
                "{name}: harness — label {before:?} before the flip, want {label:?}"
            ));
        }
        if !requested {
            offenders.push(format!(
                "{name}: the declaring-site flip requested no frame"
            ));
        }
        if after != want_after {
            offenders.push(format!(
                "{name}: after the declaring site changes, the OPEN overlay shapes \
                 {after:?}, expected {want_after:?} under its label/data policy"
            ));
        }
        if let Some((before, after)) = families {
            if before != "Courier" || after != "Georgia" {
                offenders.push(format!("{name}: data editor must inherit the live font-family change, got {before:?} -> {after:?}"));
            }
        }
    }
    verdict(
        "do not follow a declaring-site change while open",
        offenders,
    );
}

/// Arm 4b — reactive, universal: the declaring site's `with_theme` payload
/// flips from brand A to brand B while the overlay is OPEN; the open overlay's
/// label ink follows (every overlay kind, host-typography ones included, reads
/// its ink from the cascade / resolved-theme channels).
#[test]
fn a_declaring_scope_change_recolors_the_open_overlay() {
    let a = role_rgb(&brand_a());
    let b = role_rgb(&brand_b());
    let rows = run_all(|k| {
        let spec = Signal::new(ThemeSpec::from_roles(brand_a(), false));
        let sp = spec.clone();
        let decl =
            move |w: Box<dyn Widget>| -> Box<dyn Widget> { Box::new(with_theme(sp.clone(), w)) };
        let (mut rt, before) = mount_open(k, &decl);
        let before = ink_rgb(label_inputs(&before, k).2);
        spec.set(ThemeSpec::from_roles(brand_b(), false));
        SignalRuntime::flush();
        rt.apply_pending_signal_dirty();
        let requested = rt.needs_redraw();
        let mut after = MockPainter::default();
        for _ in 0..3 {
            rt.tick(&[], VIEW, &mut after);
        }
        (before, requested, ink_rgb(label_inputs(&after, k).2))
    });
    let mut offenders = Vec::new();
    for (name, (before, requested, after)) in &rows {
        if !a.contains(before) {
            offenders.push(format!(
                "{name}: harness — ink #{before:06X} before the flip is not brand A"
            ));
        }
        if !requested {
            offenders.push(format!(
                "{name}: the declaring-site scope flip requested no frame"
            ));
        }
        if !b.contains(after) {
            offenders.push(format!(
                "{name}: after the declaring site's scope flips to brand B the OPEN \
                 overlay still inks #{after:06X}"
            ));
        }
    }
    verdict(
        "do not follow a declaring-site scope change while open",
        offenders,
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// MODAL × EVERY INHERITED `Styled` PROPERTY (the card's table-driven witness)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, Debug)]
enum Prop {
    Color,
    FontFamily,
    FontSize,
    FontWeight,
    FontStyle,
    TextAlign,
    LineHeight,
    LetterSpacing,
    WordSpacing,
    TextDecoration,
    TextTransform,
}

const PROPS: [Prop; 11] = [
    Prop::Color,
    Prop::FontFamily,
    Prop::FontSize,
    Prop::FontWeight,
    Prop::FontStyle,
    Prop::TextAlign,
    Prop::LineHeight,
    Prop::LetterSpacing,
    Prop::WordSpacing,
    Prop::TextDecoration,
    Prop::TextTransform,
];

fn with_prop(c: Container, p: Prop) -> Container {
    match p {
        Prop::Color => c.color(Color::rgb(0xC0, 0x11, 0xEE)),
        Prop::FontFamily => c.font_family("Courier".to_string()),
        Prop::FontSize => c.font_size(31.0),
        Prop::FontWeight => c.font_weight(FontWeight::Bold),
        Prop::FontStyle => c.font_style(FontStyle::Italic),
        Prop::TextAlign => c.text_align(TextAlign::Center),
        Prop::LineHeight => c.line_height(2.5),
        Prop::LetterSpacing => c.letter_spacing(3.0),
        Prop::WordSpacing => c.word_spacing(6.0),
        Prop::TextDecoration => c.text_decoration(TextDecoration::Underline),
        Prop::TextTransform => c.text_transform(TextTransform::Uppercase),
    }
}

/// The complete shaping key of the first / last paragraph shaped from `label`.
fn key_of(p: &MockPainter, label: &str) -> Option<openapp_paint::PaintCacheKey> {
    label_record(p, label).and_then(|r| r.cache_key.clone())
}

/// One frame of `root` (in-tree only) — the control lane.
fn in_tree_key(
    root: impl FnOnce() -> Box<dyn Widget>,
    label: &str,
) -> Option<openapp_paint::PaintCacheKey> {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.set_find_bar(openapp_widgets::find_bar_surface);
    rt.subscribe_theme(Signal::new(brand_a()));
    let w = rt.scope_run(root);
    let (root, _) = rt.insert_dyn_scoped(w);
    rt.set_root(root);
    let mut p = MockPainter::default();
    for _ in 0..3 {
        rt.tick(&[], VIEW, &mut p);
    }
    key_of(&p, label)
}

#[test]
fn every_inherited_styled_property_reaches_an_open_modal() {
    let rows: Vec<(Prop, bool, bool)> = on_main(|| {
        let modal = kinds().into_iter().next().expect("modal kind first");
        assert_eq!(modal.name, "ModalDialog");
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let ctrl_plain = in_tree_key(|| Box::new(column().child(text("ovctrl"))), "ovctrl");
        let (_rt, p) = mount_open(&modal, &plain);
        let modal_plain = key_of(&p, modal.label);
        PROPS
            .iter()
            .map(|&prop| {
                let ctrl = in_tree_key(
                    move || {
                        Box::new(column().child(with_prop(container(), prop).body(text("ovctrl"))))
                    },
                    "ovctrl",
                );
                let decl = move |w: Box<dyn Widget>| -> Box<dyn Widget> {
                    Box::new(with_prop(container(), prop).body(w))
                };
                let (_rt, p) = mount_open(&modal, &decl);
                (
                    prop,
                    ctrl != ctrl_plain,
                    key_of(&p, modal.label) != modal_plain,
                )
            })
            .collect()
    });
    let mut offenders = Vec::new();
    for (prop, control_moves, modal_moves) in &rows {
        if !control_moves {
            eprintln!("{prop:?}: not observable in a label's shaping key (control does not move) — skipped");
            continue;
        }
        if !modal_moves {
            offenders.push(format!(
                "{prop:?}: an in-tree label under the declaring container is shaped \
                 differently, the open modal's label is not"
            ));
        }
    }
    assert!(
        offenders.is_empty(),
        "{} inherited `Styled` propert(ies) never reach a modal from its declaring \
         node (the modal cascades from the WINDOW root):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// N5 — a `with_theme` INSIDE detached popup content is honoured (SPEC footgun
// N5 said it was a silent no-op): its subtree measures AND paints scoped.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn a_with_theme_inside_popup_content_scopes_its_subtree() {
    let b = role_rgb(&brand_b());
    let row = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let n5 = Kind {
            name: "popup_when content wrapped in with_theme",
            label: "ovn5",
            measured: true,
            host_typography: false,
            text_semantics: TextSemantics::Label,
            build: || {
                let open = Signal::new(false);
                Built {
                    widget: Box::new(popup_when(open.clone(), || {
                        with_theme(ThemeSpec::from_roles(brand_b(), false), text("ovn5"))
                    })),
                    open: Box::new(move |_| {
                        open.set(true);
                        None
                    }),
                }
            },
            setup: no_setup,
        };
        let (rt, p) = mount_open(&n5, &plain);
        let rec = label_record(&p, n5.label)
            .expect("the popup painted its scoped label")
            .clone();
        let (_, _, size, ink) = rec.cache_key.as_ref().unwrap().paragraph_inputs_for_test();
        let painted = openapp_geo::space::Rect {
            origin: rec.origin,
            size: rec.intrinsic_size,
        };
        let popup = rt
            .mounted_popup_ids()
            .last()
            .and_then(|id| rt.bounds_for_test_support().get(*id));
        (ink, size, painted, popup)
    });
    let (ink, size, painted, popup) = row;
    assert!(
        b.contains(&ink_rgb(ink)),
        "N5: a label inside `with_theme(brand B)` in popup content paints #{:06X}, \
         not a brand-B role — the scope inside detached content is a no-op",
        ink_rgb(ink)
    );
    assert!(
        size as f32 / 100.0 > Theme::light().type_scale.body + 0.5,
        "N5: the scoped label is shaped at {:.2}px — the scope's 1.5× ramp never reached it",
        size as f32 / 100.0
    );
    let popup = popup.expect("N5 harness: the popup has committed bounds");
    let e = 0.51;
    assert!(
        painted.origin.y + painted.size.height <= popup.origin.y + popup.size.height + e
            && painted.origin.x + painted.size.width <= popup.origin.x + popup.size.width + e,
        "N5 (measure == paint): the scoped label paints at {painted:?} but the popup \
         measured {popup:?} — the ephemeral measure ignores the content's scope"
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// Q3 — the tooltip bubble reads ROLES, never the inherited ink: fill =
// `on_background` @ 0xF2, text = `background`, whatever `color` the owner's
// ancestors set.
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn the_tooltip_bubble_reads_roles_not_the_inherited_ink() {
    let rows = run_all(|k| {
        if k.name != "Tooltip (owner)" {
            return None;
        }
        let tinted = |w: Box<dyn Widget>| -> Box<dyn Widget> {
            Box::new(container().color(Color::rgb(0xC0, 0x11, 0xEE)).body(w))
        };
        let mut out = Vec::new();
        for (arm, decl) in [
            ("plain", &plain as &dyn Fn(_) -> _),
            ("tinted owner", &tinted),
        ] {
            let (_rt, p) = mount_open(k, decl);
            let rec = label_record(&p, k.label).expect("tooltip painted").clone();
            let ink = rec
                .cache_key
                .as_ref()
                .unwrap()
                .paragraph_inputs_for_test()
                .3;
            let fill = p.calls.iter().rev().find_map(|c| match c {
                openapp_paint::test_support::mock::PaintCall::FillRrect {
                    rect,
                    paint: openapp_paint::Paint::Solid(c),
                    ..
                } if rect.contains(rec.origin) => Some(*c),
                _ => None,
            });
            out.push((arm, ink, fill));
        }
        Some(out)
    });
    let a = brand_a();
    let want_fill = a.on_background.with_alpha(0xF2);
    let want_ink = a.background;
    let mut offenders = Vec::new();
    for (_, row) in rows {
        for (arm, ink, fill) in row.into_iter().flatten() {
            if ink != pack(want_ink) {
                offenders.push(format!(
                    "{arm}: tooltip text ink #{:08X}, want the `background` role #{:08X}",
                    ink,
                    pack(want_ink)
                ));
            }
            if fill != Some(want_fill) {
                offenders.push(format!(
                    "{arm}: tooltip bubble fill {fill:?}, want `on_background` @ 0xF2 {want_fill:?}"
                ));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "the tooltip bubble must read the `on_background` / `background` roles:\n  {}",
        offenders.join("\n  ")
    );
}

/// The paragraph key's packed `rgba` of `c`.
fn pack(c: Color) -> u32 {
    (u32::from(c.r()) << 24) | (u32::from(c.g()) << 16) | (u32::from(c.b()) << 8) | u32::from(c.a())
}

#[test]
fn tooltip_opening_record_survives_a_truly_idle_followup() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let cases = kinds();
        let kind = cases
            .iter()
            .find(|kind| kind.name == "Tooltip (owner)")
            .unwrap();
        let (mut mounted, opening) = mount_open(kind, &plain);
        assert!(
            label_record(&opening, kind.label).is_some(),
            "the opening frame itself contains the actual tooltip label"
        );
        let root_work = mounted.root_solve_work_for_test();
        let bubble_geometry: Vec<_> = mounted
            .bounds_snapshot_for_test()
            .into_iter()
            .filter(|(id, _)| {
                mounted
                    .arena()
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "TooltipBubble")
            })
            .collect();
        assert_eq!(
            bubble_geometry.len(),
            1,
            "one actual published tooltip bubble"
        );
        let repeated = tick(&mut mounted, &[]);
        // Installed detached presenters intentionally recompose their
        // backdrop; only layout must stay idle.
        assert_eq!(
            mounted.root_solve_work_for_test(),
            root_work,
            "required backdrop recomposition does not resolve unchanged roots"
        );
        let after: Vec<_> = mounted
            .bounds_snapshot_for_test()
            .into_iter()
            .filter(|(id, _)| {
                mounted
                    .arena()
                    .get(*id)
                    .is_some_and(|widget| widget.type_name() == "TooltipBubble")
            })
            .collect();
        assert_eq!(
            after, bubble_geometry,
            "recomposition preserves exact published tooltip geometry"
        );
        assert!(
            label_record(&repeated, kind.label).is_some(),
            "backdrop recomposition retains the visible tooltip"
        );
        assert!(
            label_record(&opening, kind.label).is_some(),
            "later composition cannot erase the opening observation"
        );
    });
}
