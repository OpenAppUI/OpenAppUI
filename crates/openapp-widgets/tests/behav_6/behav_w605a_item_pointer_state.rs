//! **w6-05a — a collection's row pointer state is produced by the runtime,
//! per item, keyed.**
//!
//! Measured on sniff 091844004 before this card: ListView, TableView and Tree
//! each keep a private `hovered_row` cell written by their own MouseMove arm
//! (position-keyed in two of them), and VirtualList — standalone or windowed,
//! the DevTools Event Log's row source — has no row pointer state at all.
//!
//! The rule (plan `reports/w6-05a-plan.md`): the runtime resolves the item
//! under the pointer from the pointer facts it already has and writes the
//! host's ONE keyed pointer state; the host paints each item's surface from
//! it. A pointer over a row lights exactly that row; a scroll under a still
//! pointer lights the row now under it; a keyed insert above the hovered item
//! keeps that item lit; nothing outside the rows (a sticky header, a shown
//! scrollbar) lights a row.
//!
//! Method: a vertical sample line through the rows' blank part is compared
//! with the same line in a REST frame (the pointer outside the host). The
//! lit band is the run of differing pixels.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Point, Rect, Size, WidgetId};
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, Selection, TableChange, TableModel, VecModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, ScrollPhase, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    column, list_view, scroll_area, table_view, text, virtual_list, ScrollController, TreeCell,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};
const ROW_H: f32 = 24.0;
const HOST_W: f32 = 240.0;
const HOST_H: f32 = 8.0 * ROW_H;
const ROWS: usize = 60;

type Build = Rc<dyn Fn() -> Box<dyn Widget>>;

/// One host of the roster: how to build it, the widget whose committed rect
/// frames its visible rows (the host itself, or the ScrollArea around a
/// windowed host), and — for a keyed host — how to insert an item above the others.
struct Host {
    name: &'static str,
    node: &'static str,
    build: Build,
    insert_above: Option<Rc<dyn Fn()>>,
}

fn labels() -> Vec<String> {
    (0..ROWS).map(|i| format!("row {i}")).collect()
}

/// A mutable one-column table of names.
#[derive(Clone)]
struct Names {
    rows: Rc<std::cell::RefCell<Vec<String>>>,
    columns: Rc<Vec<ColumnSpec<u8>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl Names {
    fn new() -> Self {
        Self {
            rows: Rc::new(std::cell::RefCell::new(labels())),
            columns: Rc::new(vec![ColumnSpec::new(
                0,
                "Name".to_string(),
                ColumnWidth::Fixed(160.0),
            )]),
            notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        }
    }
}

impl TableModel for Names {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        self.rows.borrow().get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for Names {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// The roster of this stage: ListView (keyed, and unkeyed), TableView
/// (keyed), Tree, VirtualList (standalone, and windowed in a ScrollArea).
fn roster() -> Vec<Host> {
    let list_model: Rc<VecModel<String>> = Rc::new(labels().into());
    let lm = Rc::clone(&list_model);
    let names = Names::new();
    let nm = names.clone();
    vec![
        Host {
            name: "ListView (keyed)",
            node: "ListView",
            build: Rc::new(move || {
                Box::new(
                    list_view(Rc::clone(&lm), |s: &String, _| text(s.clone()))
                        .selection(Signal::new(Selection::default()), |s: &String| s.clone())
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                )
            }),
            insert_above: Some(Rc::new(move || {
                list_model.insert(0, "inserted".to_string())
            })),
        },
        Host {
            name: "ListView (unkeyed)",
            node: "ListView",
            build: Rc::new(|| {
                Box::new(
                    list_view(Rc::new(VecModel::from(labels())), |s: &String, _| {
                        text(s.clone())
                    })
                    .row_height(ROW_H)
                    .width(HOST_W)
                    .height(HOST_H),
                )
            }),
            // An unbound list's rows are keyed by position (w5-24's
            // `PositionKeys`): an insert above moves the item, not the key.
            insert_above: None,
        },
        Host {
            name: "TableView (keyed)",
            node: "TableView",
            build: Rc::new(move || {
                Box::new(
                    table_view(nm.clone())
                        .selection(Signal::new(Selection::default()), |row| {
                            row.model().cell(row.index(), 0).unwrap_or_default()
                        })
                        .cell_template(|_, _, name: &String| text(name.clone()))
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                )
            }),
            insert_above: Some(Rc::new(move || {
                names.rows.borrow_mut().insert(0, "inserted".to_string());
                names.notifier.notify(&TableChange::Reset);
            })),
        },
        Host {
            name: "Tree",
            // The Tree is its content; its visible rows are the ScrollArea's.
            node: "ScrollArea",
            build: Rc::new(|| {
                let mut model = MapTreeModel::new(0u32, "root".to_owned());
                for id in 1..=ROWS as u32 {
                    model.insert_child(0, id, format!("row {id}")).unwrap();
                }
                Box::new(
                    scroll_area(
                        openapp_widgets::tree(model, TreeCell::display)
                            .row_height(ROW_H)
                            .expanded(Signal::new(HashSet::from([0u32]))),
                    )
                    .width(HOST_W)
                    .height(HOST_H),
                )
            }),
            insert_above: None,
        },
        Host {
            name: "VirtualList",
            node: "VirtualList",
            build: Rc::new(|| {
                Box::new(
                    virtual_list(openapp_model::RangeModel::new(0..ROWS), |i: &usize, _| {
                        text(format!("row {i}"))
                    })
                    .row_height(ROW_H)
                    .width(HOST_W)
                    .height(HOST_H),
                )
            }),
            insert_above: None,
        },
        Host {
            name: "VirtualList (windowed)",
            node: "ScrollArea",
            build: Rc::new(|| {
                let c = ScrollController::new();
                Box::new(
                    scroll_area(
                        virtual_list(openapp_model::RangeModel::new(0..ROWS), |i: &usize, _| {
                            text(format!("row {i}"))
                        })
                        .row_height(ROW_H)
                        .scroll(c.clone())
                        .parent_offset_windowing(true),
                    )
                    .with_controller(c)
                    .width(HOST_W)
                    .height(HOST_H),
                )
            }),
            insert_above: None,
        },
    ]
}

// ── Harness ───────────────────────────────────────────────────────────────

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

fn mount(build: &Build, look: &Look) -> HeadlessHarness<WidgetApp> {
    let build = Rc::clone(build);
    let theme = if look.dark {
        Theme::dark()
    } else {
        Theme::light()
    };
    let app =
        WidgetApp::new(move || WidgetApp::root(column().child(build()))).theme(Signal::new(theme));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        let __w606_mount_scale = look.scale;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .scale_factor(__w606_mount_scale)
            .unpainted()
            .install(__w606_mount_app)
    };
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
    h
}

/// The committed rect of the host's node (a generic widget's type name is
/// its path with parameters).
fn host_rect(h: &HeadlessHarness<WidgetApp>, name: &str) -> Rect {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = rt.root().expect("root");
    let (generic, plain) = (format!("::{name}<"), format!("::{name}"));
    let id: WidgetId = rt
        .descendants(root)
        .into_iter()
        .find(|id| {
            let tn = rt.arena().get(*id).map(|w| w.type_name()).unwrap_or("");
            tn == name || tn.contains(&generic) || tn.ends_with(&plain)
        })
        .unwrap_or_else(|| panic!("{name} is mounted"));
    h.widget_bounds(id).expect("committed rect")
}

/// The sample line: logical x through the rows' blank part (away from the
/// row text, which starts at the leading edge, and from the bar strip at the
/// trailing edge), and the logical y of every whole pixel of the host.
fn sample_x(host: Rect, rtl: bool) -> f32 {
    if rtl {
        host.origin.x + 40.0
    } else {
        host.origin.x + host.size.width - 40.0
    }
}

fn column_of(h: &mut HeadlessHarness<WidgetApp>, x: f32, host: Rect) -> Vec<(f32, [u8; 4])> {
    let (phys_w, _) = h.physical_size();
    let s = phys_w as f32 / WIN.width;
    let fb = h.framebuffer_rgba();
    let mut out = Vec::new();
    let mut y = host.origin.y.ceil();
    while y < host.origin.y + host.size.height - 1.0 {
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

/// Exactly one lit band, one row tall, containing `y`.
fn one_band_at(runs: &[(f32, f32)], y: f32) -> Result<(), String> {
    match runs {
        [(a, b)] if *a <= y && y <= *b + 1.0 && (b - a + 1.0 - ROW_H).abs() <= 2.0 => Ok(()),
        _ => Err(format!(
            "lit runs {runs:?}, want one band of {ROW_H} px containing y = {y}"
        )),
    }
}

/// The pointer's y over the 5th visible row of the host (below any header).
fn over_a_row(host: Rect) -> f32 {
    host.origin.y + host.size.height - 3.5 * ROW_H
}

/// A point beside the host (the rows span its width in either direction).
fn outside(host: Rect) -> Point {
    Point::new(
        host.origin.x + host.size.width + 40.0,
        host.origin.y + host.size.height * 0.5,
    )
}

// ── The sweep ─────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a pointer over a row of each item host lights exactly that row (one band, one row tall, under the pointer, against a rest frame with the pointer outside), and moving it off the host leaves every row at rest — ListView keyed and unkeyed, TableView, Tree, VirtualList standalone and windowed; light and dark, 1× and 2×, LTR and RTL
#[test]
fn a_pointer_over_a_row_lights_exactly_that_row() {
    on_main(|| {
        let mut failures = Vec::new();
        for dark in [false, true] {
            for scale in [1.0, 2.0] {
                for rtl in [false, true] {
                    let look = Look { dark, scale, rtl };
                    for host in roster() {
                        let d = format!("{} [{}]", host.name, look.name());
                        let mut h = mount(&host.build, &look);
                        let r = host_rect(&h, host.node);
                        let x = sample_x(r, rtl);
                        {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = outside(r);
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let pos: Point = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::MouseMove {
                                    pos,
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
                        };
                        let rest = column_of(&mut h, x, r);
                        let y = over_a_row(r);
                        {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = Point::new(x, y);
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let pos: Point = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::MouseMove {
                                    pos,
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
                        };
                        let lit = column_of(&mut h, x, r);
                        if let Err(e) = one_band_at(&lit_runs(&lit, &rest), y) {
                            failures.push(format!("{d}: pointer over a row — {e}"));
                        }
                        {
                            let __w606_input_0 = &mut h;
                            let __w606_input_1 = outside(r);
                            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                            let pos: Point = __w606_input_1;
                            let _ = h.dispatch_event(
                                &openapp_platform::input_recipe::MouseMove {
                                    pos,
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
                        };
                        let left = column_of(&mut h, x, r);
                        let runs = lit_runs(&left, &rest);
                        if !runs.is_empty() {
                            failures.push(format!(
                                "{d}: pointer moved off the host — rows still lit at {runs:?}"
                            ));
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a pointer over a row lights exactly that row:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a scroll under a STILL pointer re-resolves the item: after a wheel the lit band is the row now under the pointer — every host
#[test]
fn a_scroll_under_a_still_pointer_lights_the_row_now_under_it() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster() {
            let mut h = mount(&host.build, &PLAIN);
            let r = host_rect(&h, host.node);
            let x = sample_x(r, false);
            let y = over_a_row(r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let __w606_input_2 = 2.5 * ROW_H;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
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
            };
            let lit = column_of(&mut h, x, r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let rest = column_of(&mut h, x, r);
            if let Err(e) = one_band_at(&lit_runs(&lit, &rest), y) {
                failures.push(format!(
                    "{}: after a wheel under a still pointer — {e}",
                    host.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a scroll re-resolves the item under a still pointer:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=hover is KEYED (R1 for hover): a keyed insert above the hovered item, with the pointer still, keeps THAT item lit — the lit band moves down one row with it; ListView and TableView (both keyed by the selection's key); an unkeyed list is position-keyed by design and not in this leg
#[test]
fn a_keyed_insert_above_the_hovered_item_keeps_it_lit() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster() {
            let Some(insert) = &host.insert_above else {
                continue;
            };
            let mut h = mount(&host.build, &PLAIN);
            let r = host_rect(&h, host.node);
            let x = sample_x(r, false);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let y = over_a_row(r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            insert();
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let lit = column_of(&mut h, x, r);
            // The rest frame of the same model state, the pointer outside.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let rest = column_of(&mut h, x, r);
            if let Err(e) = one_band_at(&lit_runs(&lit, &rest), y + ROW_H) {
                failures.push(format!("{}: after an insert above the hovered item — {e} (the item moved one row down)", host.name));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a keyed insert keeps the hovered item lit:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=guard; mechanism=a pointer over TableView's sticky header band hovers no row, also when a scrolled row lies under the band (w5-104's body is the item region); precondition: the body is scrolled part of a row, so row 0 lies under the header
#[test]
fn a_pointer_over_a_tables_header_hovers_no_row() {
    on_main(|| {
        let controller = ScrollController::new();
        let c = controller.clone();
        let build: Build = Rc::new(move || {
            Box::new(
                table_view(Names::new())
                    .selection(Signal::new(Selection::default()), |row| {
                        row.model().cell(row.index(), 0).unwrap_or_default()
                    })
                    .cell_template(|_, _, name: &String| text(name.clone()))
                    .row_height(ROW_H)
                    .scroll(c.clone())
                    .width(HOST_W)
                    .height(HOST_H),
            )
        });
        let mut h = mount(&build, &PLAIN);
        let r = host_rect(&h, "TableView");
        let x = sample_x(r, false);
        // The header's bottom edge, measured: unscrolled, row 0's lit band
        // starts there (the header's height is the theme's, not a constant).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = outside(r);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let rest = column_of(&mut h, x, r);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, r.origin.y + 40.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let row0 = lit_runs(&column_of(&mut h, x, r), &rest);
        let header_bottom = row0
            .first()
            .map(|(top, _)| *top)
            .expect("precondition: hovering row 0 lit a band");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, over_a_row(r));
            let __w606_input_2 = 0.5 * ROW_H;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let delta_y: f32 = __w606_input_2;
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos,
                delta_x: 0.0,
                delta_y,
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
        };
        let scrolled = controller.offset_signal().peek().y;
        assert!(
            scrolled > 3.0 && scrolled < ROW_H,
            "precondition: the body scrolled part of a row (row 0 under the header), offset {scrolled}"
        );
        // 3 px up into the header band: row 0 (its top now `scrolled` above the
        // header's bottom) lies under the pointer there.
        let y = header_bottom - 3.0;
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = outside(r);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let rest = column_of(&mut h, x, r);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let over_header = column_of(&mut h, x, r);
        let runs = lit_runs(&over_header, &rest);
        assert!(
            runs.is_empty(),
            "[w6-05a] a pointer over the header lit rows at {runs:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a pointer over a SHOWN Interactive scrollbar strip hovers no row (the bar is chrome over the rows) — every host: its own bar (ListView, TableView, VirtualList) or the wrapping ScrollArea's (Tree, windowed VirtualList), shown by a wheel (Auto); the rows' sample line away from the strip stays at rest
#[test]
fn a_pointer_over_a_shown_scrollbar_hovers_no_row() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster() {
            let mut h = mount(&host.build, &PLAIN);
            let r = host_rect(&h, host.node);
            let x = sample_x(r, false);
            let y = over_a_row(r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let __w606_input_2 = ROW_H;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let delta_y: f32 = __w606_input_2;
                let _ = h.dispatch_event(&UiEvent::Scroll {
                    pos,
                    delta_x: 0.0,
                    delta_y,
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
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let rest = column_of(&mut h, x, r);
            // The interactive strip is 12 px at the trailing edge.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(r.origin.x + r.size.width - 5.0, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let over_bar = column_of(&mut h, x, r);
            let runs = lit_runs(&over_bar, &rest);
            if !runs.is_empty() {
                failures.push(format!(
                    "{}: a pointer over the shown bar lit rows at {runs:?}",
                    host.name
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a pointer over a shown scrollbar hovers no row:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a held mouse-down on a row keeps that row lit as the pressed item while held over it, and a release over it leaves it hovered — every host (the row under a held press is lit; the press on an unlit VirtualList row shows nothing today)
#[test]
fn a_held_press_on_a_row_keeps_it_lit() {
    on_main(|| {
        let mut failures = Vec::new();
        for host in roster() {
            let mut h = mount(&host.build, &PLAIN);
            let r = host_rect(&h, host.node);
            let x = sample_x(r, false);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let rest = column_of(&mut h, x, r);
            let y = over_a_row(r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos,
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
            };
            let held = column_of(&mut h, x, r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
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
            };
            if let Err(e) = one_band_at(&lit_runs(&held, &rest), y) {
                failures.push(format!("{}: held down over a row — {e}", host.name));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a held press keeps its row lit:\n{}",
            failures.join("\n")
        );
    });
}

// ── With the fix: the producer's work ─────────────────────────────────────

type Slot<T> = Rc<std::cell::RefCell<Option<T>>>;

/// A keyed ListView whose pointer state and row-template calls the test
/// keeps hold of after mounting.
fn observed_list() -> (
    Build,
    Slot<openapp_widget::ItemPointerState<String>>,
    Rc<std::cell::Cell<u32>>,
) {
    let model: Rc<VecModel<String>> = Rc::new(labels().into());
    let state: Slot<openapp_widget::ItemPointerState<String>> = Rc::default();
    let templates = Rc::new(std::cell::Cell::new(0u32));
    let (st, tp) = (Rc::clone(&state), Rc::clone(&templates));
    let build: Build = Rc::new(move || {
        let tp = Rc::clone(&tp);
        let list = list_view(Rc::clone(&model), move |s: &String, _| {
            tp.set(tp.get() + 1);
            text(s.clone())
        })
        .selection(Signal::new(Selection::default()), |s: &String| s.clone())
        .row_height(ROW_H)
        .width(HOST_W)
        .height(HOST_H);
        *st.borrow_mut() = Some(list.item_pointer_for_test());
        Box::new(list)
    });
    (build, state, templates)
}

fn key(row: usize) -> Option<String> {
    Some(format!("row {row}"))
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=ONE producer per host: over a ListView (the host; its inner VirtualList is no node and declares none) the runtime writes the one pointer state once per ROW change and never for a move inside a row, reads the host's rows (keys + geometry) once per move, damages only the two rows that changed, and re-runs no row template; precondition: the pointer rests outside the host first
#[test]
fn a_list_view_takes_one_pointer_write_per_row_change() {
    on_main(|| {
        let (build, state, templates) = observed_list();
        let mut h = mount(&build, &PLAIN);
        let state = state.borrow().clone().expect("the list was built");
        let r = host_rect(&h, "ListView");
        let x = sample_x(r, false);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = outside(r);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let y = r.origin.y + 2.5 * ROW_H;
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        assert_eq!(
            state.peek().hovered,
            key(2),
            "precondition: the pointer is over row 2"
        );
        let (writes, reads, built) = (
            state.writes_for_test(),
            state.geometry_reads_for_test(),
            templates.get(),
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y + 4.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        assert_eq!(
            state.writes_for_test(),
            writes,
            "a move inside row 2 wrote the pointer state"
        );
        assert_eq!(
            state.geometry_reads_for_test(),
            reads + 1,
            "a move read the host's rows other than once"
        );

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(x, y + ROW_H),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(state.peek().hovered, key(3), "the pointer moved onto row 3");
        assert_eq!(
            state.writes_for_test(),
            writes + 1,
            "a row change wrote the pointer state other than once"
        );
        assert_eq!(
            state.geometry_reads_for_test(),
            reads + 2,
            "a move read the host's rows other than once"
        );
        let rows = Rect::new(
            r.origin.x,
            r.origin.y + 2.0 * ROW_H,
            r.size.width,
            2.0 * ROW_H,
        );
        let damage = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .last_damage_rects_for_test();
        assert!(!damage.is_empty(), "precondition: the row change painted");
        for d in &damage {
            let inside = d.origin.x >= rows.origin.x - 1.0
                && d.origin.y >= rows.origin.y - 1.0
                && d.origin.x + d.size.width <= rows.origin.x + rows.size.width + 1.0
                && d.origin.y + d.size.height <= rows.origin.y + rows.size.height + 1.0;
            assert!(
                inside,
                "a row change damaged {d:?}, outside rows 2 and 3 ({rows:?})"
            );
        }
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            templates.get(),
            built,
            "a pointer move re-ran the row template"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=active is the item a held press started on, only while the pointer is over it (the stated choice: moved off while held → not active; moved BACK while still held → active again; released → not active, still hovered)
#[test]
fn a_held_item_is_active_only_while_the_pointer_is_over_it() {
    on_main(|| {
        let (build, state, _) = observed_list();
        let mut h = mount(&build, &PLAIN);
        let state = state.borrow().clone().expect("the list was built");
        let r = host_rect(&h, "ListView");
        let x = sample_x(r, false);
        let y = r.origin.y + 2.5 * ROW_H;
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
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
        };
        let p = state.peek();
        assert_eq!(
            (p.hovered, p.active),
            (key(2), key(2)),
            "held down on row 2"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y + ROW_H);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let p = state.peek();
        assert_eq!(
            (p.hovered, p.active),
            (key(3), None),
            "held, moved off row 2 onto row 3"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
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
        };
        let p = state.peek();
        assert_eq!(
            (p.hovered, p.active),
            (key(2), key(2)),
            "held, moved back onto row 2"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, y);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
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
        };
        let p = state.peek();
        assert_eq!((p.hovered, p.active), (key(2), None), "released over row 2");
    });
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a Tree walks its visible rows ONCE per model publication or expansion change and never for a pointer move or a scroll (the item host and paint read positions from the one list); precondition: the tree is scrollable and the moves cross rows
#[test]
fn a_tree_walks_its_rows_once_per_model_or_expansion_change() {
    on_main(|| {
        let mut model = MapTreeModel::new(0u32, "root".to_owned());
        for id in 1..=ROWS as u32 {
            model.insert_child(0, id, format!("row {id}")).unwrap();
        }
        model.insert_child(1, 1000, "child".to_owned()).unwrap();
        let handle = model.clone();
        let expanded = Signal::new(HashSet::from([0u32]));
        let builds: Slot<Rc<std::cell::Cell<u32>>> = Rc::default();
        let (ex, bs) = (expanded.clone(), Rc::clone(&builds));
        let build: Build = Rc::new(move || {
            let tree = openapp_widgets::tree(model.clone(), TreeCell::display)
                .row_height(ROW_H)
                .expanded(ex.clone());
            *bs.borrow_mut() = Some(tree.rows_builds_for_test());
            Box::new(scroll_area(tree).width(HOST_W).height(HOST_H))
        });
        let mut h = mount(&build, &PLAIN);
        let builds = builds.borrow().clone().expect("the tree was built");
        let r = host_rect(&h, "ScrollArea");
        let x = sample_x(r, false);
        let settled = builds.get();
        assert!(settled >= 1, "precondition: the tree walked its rows");
        for row in 0..5 {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, r.origin.y + (row as f32 + 0.5) * ROW_H);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, r.origin.y + ROW_H);
            let __w606_input_2 = 2.0 * ROW_H;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let delta_y: f32 = __w606_input_2;
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos,
                delta_x: 0.0,
                delta_y,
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(x, r.origin.y + ROW_H);
            let __w606_input_2 = 3.0 * ROW_H;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;
            let delta_y: f32 = __w606_input_2;
            let _ = h.dispatch_event(&UiEvent::Scroll {
                pos,
                delta_x: 0.0,
                delta_y,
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
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            builds.get(),
            settled,
            "pointer moves and scrolls walked the tree"
        );
        expanded.update(|set| {
            set.insert(1);
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            builds.get(),
            settled + 1,
            "one expansion change walked the tree other than once"
        );
        let mut handle = handle;
        handle.insert_child(2, 2000, "late".to_owned()).unwrap();
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            builds.get(),
            settled + 2,
            "one model change walked the tree other than once"
        );
    });
}

// ── The producer's strip rule, per bar kind ───────────────────────────────

/// A bare item host: `ROWS` rows of `ROW_H` in a scroll viewport whose bar is
/// `kind`, always shown — the producer's contract without any stock widget.
struct BarRows {
    sizing: openapp_widget::LayoutStyle,
    kind: openapp_widget::ScrollbarKind,
    controller: ScrollController,
    items: openapp_widget::ItemPointerState<usize>,
}

struct Positions(usize);

impl openapp_widget::RowKeys<usize> for Positions {
    fn len(&self) -> usize {
        self.0
    }
    fn key_at(&self, position: usize) -> Option<usize> {
        (position < self.0).then_some(position)
    }
    fn position(&self, key: &usize) -> Option<usize> {
        (*key < self.0).then_some(*key)
    }
}

impl openapp_widget::Renderable for BarRows {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl openapp_widget::Sizable for BarRows {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for BarRows {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: HOST_W,
            height: HOST_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.scroll_viewport(
            openapp_widget::ScrollViewport::new(
                &self.controller,
                openapp_widget::ScrollAxes::Vertical,
                openapp_widget::EdgePolicy::Chain,
            )
            .extent(
                |_: &Self,
                 _ctx,
                 bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>| {
                    Size {
                        width: bounds.size.width,
                        height: ROWS as f32 * ROW_H,
                    }
                },
            )
            .scrollbar(self.kind, openapp_widget::ScrollbarMode::Always),
        );
        mount.item_host(openapp_widget::ItemHost::new(
            &self.items,
            |_: &Self| Rc::new(Positions(ROWS)) as Rc<dyn openapp_widget::RowKeys<usize>>,
            |_: &Self, bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>| {
                openapp_widget::ItemGeometry::uniform(bounds.origin.y, ROW_H)
            },
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=the producer's strip rule per bar kind, on a bare item host with its bar always shown: over an Interactive strip the pointer is over NO row (the strip takes the pointer — chrome over the rows); over an Indicator strip it is over the row beneath, BY DESIGN (an Indicator never takes the pointer — `ScrollbarKind::Indicator`: the popup lists, ColumnView's horizontal bar); precondition: the same rows answer the same point's y a strip-width inboard
#[test]
fn over_a_bar_strip_the_pointer_is_over_no_row_unless_the_bar_is_an_indicator() {
    on_main(|| {
        for (kind, want) in [
            (openapp_widget::ScrollbarKind::Interactive, None),
            (openapp_widget::ScrollbarKind::Indicator, Some(2)),
        ] {
            let items = openapp_widget::ItemPointerState::new();
            let it = items.clone();
            let build: Build = Rc::new(move || {
                Box::new(BarRows {
                    sizing: openapp_widget::LayoutStyle::default(),
                    kind,
                    controller: ScrollController::new(),
                    items: it.clone(),
                })
            });
            let mut h = mount(&build, &PLAIN);
            let r = host_rect(&h, "BarRows");
            let y = r.origin.y + 2.5 * ROW_H;
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(r.origin.x + r.size.width - 20.0, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            assert_eq!(
                items.peek().hovered,
                Some(2),
                "precondition ({kind:?}): inboard of the strip the pointer is over row 2"
            );
            // Inside both strips: the Interactive one spans the trailing 12 px,
            // the Indicator one the 3 px that end 2 px in.
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(r.origin.x + r.size.width - 3.5, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            assert_eq!(
                items.peek().hovered,
                want,
                "[w6-05a] over the {kind:?} strip the pointer is over row {want:?}"
            );
        }
    });
}

// ── A disabled row is no item ─────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L8; kind=mechanism-witness; mechanism=a press on a DISABLED row (every row disabled by the collection's `row_enabled`) returns Ignored, selects nothing and lights no row, neither hovered nor held — the house rule of a disabled control (a disabled Button's press is Ignored, button.rs); ListView, TableView and Tree (VirtualList has no row eligibility and no selection: every row is an item); precondition: the pointer is over a row band
#[test]
fn a_press_on_a_disabled_row_is_ignored_selects_nothing_and_lights_nothing() {
    on_main(|| {
        let mut failures = Vec::new();
        let list_sel = Signal::new(Selection::<String>::default());
        let table_sel = Signal::new(Selection::<String>::default());
        let tree_sel = Signal::new(Selection::<u32>::default());
        let (ls, ts, rs) = (list_sel.clone(), table_sel.clone(), tree_sel.clone());
        let hosts: [(&str, &str, Build); 3] = [
            (
                "ListView",
                "ListView",
                Rc::new(move || {
                    Box::new(
                        list_view(Rc::new(VecModel::from(labels())), |s: &String, _| {
                            text(s.clone())
                        })
                        .selection(ls.clone(), |s: &String| s.clone())
                        .row_enabled(|_: &String| false)
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                    )
                }),
            ),
            (
                "TableView",
                "TableView",
                Rc::new(move || {
                    Box::new(
                        table_view(Names::new())
                            .selection(ts.clone(), |row| {
                                row.model().cell(row.index(), 0).unwrap_or_default()
                            })
                            .row_enabled(|_| false)
                            .cell_template(|_, _, name: &String| text(name.clone()))
                            .row_height(ROW_H)
                            .width(HOST_W)
                            .height(HOST_H),
                    )
                }),
            ),
            (
                "Tree",
                "ScrollArea",
                Rc::new(move || {
                    let mut model = MapTreeModel::new(0u32, "root".to_owned());
                    for id in 1..=ROWS as u32 {
                        model.insert_child(0, id, format!("row {id}")).unwrap();
                    }
                    Box::new(
                        scroll_area(
                            openapp_widgets::tree(model, TreeCell::display)
                                .row_height(ROW_H)
                                .expanded(Signal::new(HashSet::from([0u32])))
                                .selection(rs.clone())
                                .row_enabled(|_: &String| false),
                        )
                        .width(HOST_W)
                        .height(HOST_H),
                    )
                }),
            ),
        ];
        for (name, node, build) in hosts {
            let mut h = mount(&build, &PLAIN);
            let r = host_rect(&h, node);
            let x = sample_x(r, false);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = outside(r);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let rest = column_of(&mut h, x, r);
            let y = over_a_row(r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos,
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
            };
            let hovered = column_of(&mut h, x, r);
            let pressed = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(x, y),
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
            let held = column_of(&mut h, x, r);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(x, y);
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let pos: Point = __w606_input_1;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos,
                        button: MouseButton::Left,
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
            };
            if pressed != openapp_platform::EventResult::Ignored {
                failures.push(format!(
                    "{name}: a press on a disabled row returned {pressed:?}, not Ignored"
                ));
            }
            for (what, frame) in [("hovered", &hovered), ("held", &held)] {
                let runs = lit_runs(frame, &rest);
                if !runs.is_empty() {
                    failures.push(format!(
                        "{name}: a disabled row lit while {what} at {runs:?}"
                    ));
                }
            }
        }
        let selected = [
            ("ListView", list_sel.peek().len()),
            ("TableView", table_sel.peek().len()),
            ("Tree", tree_sel.peek().len()),
        ];
        for (name, n) in selected {
            if n != 0 {
                failures.push(format!(
                    "{name}: a press on a disabled row selected {n} row(s)"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w6-05a] a disabled row is no item:\n{}",
            failures.join("\n")
        );
    });
}
