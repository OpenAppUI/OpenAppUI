//! **w5-105b — in a right-to-left window every child stands at the mirror of
//! where it stands left-to-right.**
//!
//! The layout direction reaches placement: a start-aligned child is at the
//! parent's right edge in a right-to-left window, an end-aligned one at the
//! left, at the root and in every container — the RTL rect is the mirror of the
//! LTR rect about the parent. A PHYSICAL alignment (`Alignment::TopLeft` …) is
//! the one exception by its contract: it stays where it is.
//!
//! Measured on 2de3f34fe (window 480×300): a Column's cross axis does not mirror
//! (default, `align(Start / End)`, `align_self(Start / End)`); a Container's
//! anchor does not (no `align`, the logical `StartTop`); the deliberate fills
//! emit a physical `TopLeft` (a GroupBox's content stays at the left); a Grid's
//! columns do not reverse; TabPanel and Wizard place their children without
//! reading the direction.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use openapp_geo::{Alignment, LayoutDirection, Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Window>;
use openapp_layout::AlignItems;
use openapp_signals::Signal;
use openapp_style::Dimension;
use openapp_widget::{SelfAlign, Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, grid, text, Container, GridTrack};

use crate::common::on_main;

const WINDOW: Size = Size {
    width: 480.0,
    height: 300.0,
};

fn leaf() -> Container {
    container()
        .width(Dimension::Px(120.0))
        .height(Dimension::Px(40.0))
}

type Build = fn() -> openapp_widget::build_arena::Child;

/// Actual native placement through each owner's Frame, in pre-order.
struct Node {
    name: String,
    hidden: bool,
    rect: Option<Rect>,
    parent: Option<Rect>,
}

fn walk(
    runtime: &openapp_widget::Runtime,
    inherited_hidden: bool,
    arena: &openapp_widget::WidgetArena,
    bounds: &openapp_widget::WidgetBounds,
    id: WidgetId,
    parent: Option<Rect>,
    out: &mut Vec<Node>,
) {
    let Some(w) = arena.get(id) else { return };
    let name = w
        .type_name()
        .rsplit("::")
        .next()
        .unwrap_or("")
        .split('<')
        .next()
        .unwrap_or("")
        .to_string();
    let hidden = inherited_hidden
        || arena
            .visibility(id)
            .eq(&openapp_widget::Visibility::HiddenSubtree);
    // Read the native placement that paints and hits a mapped presenter's
    // child.
    let rect = bounds
        .get(id)
        .and_then(|rect| runtime.committed_rect_to_window_for_test(id, rect))
        // The mapping above clips to every enclosing viewport, and a clip
        // answers the zero rect for a box with no area: a zero-height popup
        // host inside a scrolled row would read as never placed. Such a box
        // is read unclipped, where a zero extent on ONE axis survives.
        .map(|rect| {
            if rect.size.width == 0.0 && rect.size.height == 0.0 {
                runtime.native_allocation_for_test(id).unwrap_or(rect)
            } else {
                rect
            }
        });
    out.push(Node {
        name,
        hidden,
        rect,
        parent,
    });
    let mut kids = Vec::new();
    w.children(&mut kids);
    for k in kids {
        walk(runtime, hidden, arena, bounds, k, rect, out);
    }
}

/// Every node of `build`'s tree, laid out in `dir` (set before the first frame).
fn nodes(build: Build, dir: LayoutDirection) -> Vec<Node> {
    openapp_text::caret::install_default_text_model_registry_factory();
    let setup = ROSTER_SETUP.with(|value| value.get());
    let app = match setup {
        RosterSetup::FindBar => WidgetApp::new(|| {
            WidgetApp::root(
                openapp_widgets::text_field(openapp_text::EditHistory::new(
                    openapp_text::GapBuffer::new(),
                ))
                .build(),
            )
        })
        .with_find_bar(openapp_widgets::find_bar_surface),
        _ => WidgetApp::new(build),
    };
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WINDOW;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    let window = h.window_id();
    h.app_mut().set_layout_direction(window, dir);
    {
        let __w606_frame_count: u64 = 8;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    match setup {
        RosterSetup::Plain => {}
        RosterSetup::Toast => {
            let queue = {
                let rt = h.app().runtime(window).unwrap();
                let ids = rt.find(openapp_platform::query::Query::type_name("ToastQueue"));
                assert_eq!(ids.len(), 1, "one actual roster queue");
                let arena = rt.arena();
                (arena.get(ids[0]).unwrap() as &dyn std::any::Any)
                    .downcast_ref::<openapp_widgets::ToastQueue>()
                    .unwrap()
                    .clone()
            };
            assert_eq!(queue.visible_count(), 1);
            let (_, end) = queue.slide_in_endpoints(0).expect("mounted toast plan");
            queue.pin_slide_coordinate_for_test(0, end);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(queue.slide_in_value(0), Some(end));
        }
        RosterSetup::Tooltip => {
            let target = h
                .find(openapp_platform::query::Query::label(
                    "RTL structural hover owner",
                ))
                .unique_ax()
                .expect("real hover producer");
            let rect = target.bounds.expect("native hover allocation");
            h.mouse_move(openapp_geo::Point::new(
                rect.origin.x + rect.size.width * 0.5,
                rect.origin.y + rect.size.height * 0.5,
            ));
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert!(
                h.find(openapp_platform::query::Query::label(
                    "RTL structural tooltip"
                ))
                .unique_ax()
                .is_some(),
                "nonempty actual tooltip"
            );
        }
        RosterSetup::FindBar => {
            use openapp_platform::{Key, Modifiers};
            assert!(h
                .app()
                .runtime(window)
                .unwrap()
                .find(openapp_platform::query::Query::type_name("FindBar"))
                .is_empty());
            h.press_key(Key::Tab);
            h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Character("f".into()),
                    modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
                    repeat: false,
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
        }
    }
    let rt = h
        .app_mut()
        .runtime_mut(window)
        .expect("the window's runtime");
    let arena = rt.arena();
    let bounds = rt.bounds_for_test_support();
    let root = rt.root().expect("mounted");
    let mut out = Vec::new();
    walk(rt, false, &arena, bounds, root, None, &mut out);
    if matches!(setup, RosterSetup::FindBar) {
        let roots: Vec<_> = rt
            .live_geometry_roots_for_test()
            .into_iter()
            .filter(|id| {
                arena
                    .get(*id)
                    .is_some_and(|widget| widget.type_name().rsplit("::").next() == Some("FindBar"))
            })
            .collect();
        assert_eq!(roots.len(), 1, "one actually installed/open FindBar root");
        walk(rt, false, &arena, bounds, roots[0], None, &mut out);
    }
    if !matches!(setup, RosterSetup::Plain) {
        assert!(
            out.iter().any(|node| matches!(
                node.name.as_str(),
                "ToastPill" | "TooltipBubble" | "TextField"
            ) && !node.hidden
                && node.parent.is_some()
                && node
                    .rect
                    .is_some_and(|rect| rect.size.width > 0.0 && rect.size.height > 0.0)),
            "presenter must materialize real nonempty children"
        );
    }
    out
}

fn fmt(r: Option<Rect>) -> String {
    r.map_or("-".into(), |r| {
        format!(
            "({},{} {}×{})",
            r.origin.x, r.origin.y, r.size.width, r.size.height
        )
    })
}

/// How a case's children must stand in RTL.
#[derive(Clone, Copy, PartialEq)]
enum Expect {
    /// At the mirror of their LTR rect about the parent.
    Mirror,
    /// Where they stand in LTR (a physical alignment).
    Same,
}

/// The lines of `build` whose RTL rect is not what `expect` says.
fn wrong(label: &str, build: Build, expect: Expect) -> Vec<String> {
    let l = nodes(build, LayoutDirection::Ltr);
    let r = nodes(build, LayoutDirection::Rtl);
    wrong_nodes(label, &l, &r, expect)
}
fn wrong_nodes(label: &str, l: &[Node], r: &[Node], expect: Expect) -> Vec<String> {
    if l.len() != r.len() {
        return vec![format!("{label}: {} nodes LTR, {} RTL", l.len(), r.len())];
    }
    let mut out = Vec::new();
    for (a, b) in l.iter().zip(r.iter()) {
        if a.name != b.name || a.hidden != b.hidden {
            out.push(format!(
                "{label}: topology/participation differs: {} hidden={} vs {} hidden={}",
                a.name, a.hidden, b.name, b.hidden
            ));
            continue;
        }
        // Structural hidden state is canonical participation, not a zero-rect heuristic.
        // A missing or fully collapsed visible allocation is never accepted.
        // A zero cross extent is valid layout geometry and still compares both axes.
        if a.hidden {
            continue;
        }
        if a.parent.is_some()
            && (a.rect.is_none_or(|rect| {
                !rect.size.width.is_finite()
                    || !rect.size.height.is_finite()
                    || rect.size.width < 0.0
                    || rect.size.height < 0.0
                    || (rect.size.width == 0.0 && rect.size.height == 0.0)
            }) || b.rect.is_none_or(|rect| {
                !rect.size.width.is_finite()
                    || !rect.size.height.is_finite()
                    || rect.size.width < 0.0
                    || rect.size.height < 0.0
                    || (rect.size.width == 0.0 && rect.size.height == 0.0)
            }))
        {
            out.push(format!(
                "{label}: visible {} lacks a valid, non-collapsed native allocation: LTR {} RTL {}",
                a.name,
                fmt(a.rect),
                fmt(b.rect)
            ));
            continue;
        }
        let (Some(la), Some(lp), Some(rb), Some(rp)) = (a.rect, a.parent, b.rect, b.parent) else {
            continue;
        };
        let want_x = match expect {
            Expect::Mirror => {
                rp.origin.x + (lp.size.width - (la.origin.x - lp.origin.x) - la.size.width)
            }
            Expect::Same => rp.origin.x + (la.origin.x - lp.origin.x),
        };
        let ok = (rb.origin.x - want_x).abs() < 0.5
            && (rb.origin.y - la.origin.y).abs() < 0.5
            && (rb.size.width - la.size.width).abs() < 0.5
            && (rb.size.height - la.size.height).abs() < 0.5;
        if !ok {
            out.push(format!(
                "{label}: {} — LTR {} in {}, RTL {} (want x {want_x})",
                a.name,
                fmt(a.rect),
                fmt(a.parent),
                fmt(b.rect)
            ));
        }
    }
    out
}

fn placement_cases() -> Vec<(&'static str, Build, Expect)> {
    vec![
        (
            "column > leaf",
            || WidgetApp::root(column().child(leaf())),
            Expect::Mirror,
        ),
        (
            "column(align Start) > leaf",
            || WidgetApp::root(column().align(AlignItems::Start).child(leaf())),
            Expect::Mirror,
        ),
        (
            "column(align End) > leaf",
            || WidgetApp::root(column().align(AlignItems::End).child(leaf())),
            Expect::Mirror,
        ),
        (
            "column(align Center) > leaf",
            || WidgetApp::root(column().align(AlignItems::Center).child(leaf())),
            Expect::Mirror,
        ),
        (
            "column > leaf.align_self(Start)",
            || WidgetApp::root(column().child(leaf().align_self(SelfAlign::Start))),
            Expect::Mirror,
        ),
        (
            "column > leaf.align_self(End)",
            || WidgetApp::root(column().child(leaf().align_self(SelfAlign::End))),
            Expect::Mirror,
        ),
        (
            "column > text",
            || WidgetApp::root(column().child(text("hug"))),
            Expect::Mirror,
        ),
        (
            "column(align Start) > text",
            || WidgetApp::root(column().align(AlignItems::Start).child(text("hug"))),
            Expect::Mirror,
        ),
        (
            "container > leaf",
            || WidgetApp::root(container().body(leaf())),
            Expect::Mirror,
        ),
        (
            "container(StartTop) > leaf",
            || WidgetApp::root(container().align(Alignment::StartTop).body(leaf())),
            Expect::Mirror,
        ),
        (
            "container(EndTop) > leaf",
            || WidgetApp::root(container().align(Alignment::EndTop).body(leaf())),
            Expect::Mirror,
        ),
        (
            "container(TopLeft, physical) > leaf",
            || WidgetApp::root(container().align(Alignment::TopLeft).body(leaf())),
            Expect::Same,
        ),
        (
            "column > group_box > leaf",
            || WidgetApp::root(column().child(openapp_widgets::group_box("Group").body(leaf()))),
            Expect::Mirror,
        ),
        (
            "grid 2×1",
            || {
                WidgetApp::root(
                    grid()
                        .columns(vec![GridTrack::Px(200.0), GridTrack::Px(200.0)])
                        .rows(vec![GridTrack::Px(100.0)])
                        .child_at(0, 0, text("first"))
                        .child_at(1, 0, leaf()),
                )
            },
            Expect::Mirror,
        ),
    ]
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=a Column (default / align Start / End / Center, a child's align_self Start / End), a Container (no align, StartTop, EndTop; physical TopLeft as the one exception), a GroupBox and a 2×1 Grid, each laid out LTR and RTL (the direction set before the first frame): every child's RTL rect is the mirror of its LTR rect about its parent (the physical TopLeft: the same rect); RED on 2de3f34fe — the Column cross axis, the Container anchor, the fills' physical TopLeft and the Grid's columns do not read the direction — closed by w5-105b
#[test]
fn every_child_stands_at_its_mirror_in_a_right_to_left_window() {
    on_main(|| {
        let mut failures = Vec::new();
        for (label, build, expect) in placement_cases() {
            failures.extend(wrong(label, build, expect));
        }
        assert!(
            failures.is_empty(),
            "[w5-105b] {} child(ren) not at their right-to-left place:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

/// A one-field form for the FormDialog row.
struct OneField(Signal<String>);
impl openapp_widget::Renderable for OneField {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for OneField {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl openapp_widgets::FormFields for OneField {
    type Values = ();
    fn fields(&self) -> Vec<openapp_widgets::FormField> {
        vec![openapp_widgets::FormField::new(
            "Name",
            openapp_widgets::FormFieldKind::text(self.0.clone()),
            false,
        )]
    }
    fn values(&self) {}
    fn validate(&self) -> Result<(), openapp_widgets::FormError> {
        Ok(())
    }
}

/// Card `w6-05b2-ii` — a two-row, one-column table for the TableView /
/// TableRowCells cases (a table's rows are mounted nodes, its cells placed
/// out of flow by the row's cell container).
#[derive(Clone)]
struct SweepTable {
    columns: Vec<openapp_model::ColumnSpec<u32>>,
    changes: openapp_model::Notifier<openapp_model::TableChange>,
}

impl SweepTable {
    fn new() -> Self {
        Self {
            columns: vec![openapp_model::ColumnSpec::new(
                0,
                "Name",
                openapp_model::ColumnWidth::Fixed(80.0),
            )],
            changes: openapp_model::Notifier::new(),
        }
    }
}

impl openapp_model::TableModel for SweepTable {
    type Item = String;
    type ColumnId = u32;
    fn row_count_untracked(&self) -> usize {
        2
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u32>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _: u32) -> Option<String> {
        Some(format!("cell {row}"))
    }
}

impl openapp_model::ModelPublisher for SweepTable {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.changes.clone()
    }
}

/// Card `w6-05b3b` — a 3×3 sheet of widget cells, frozen 1×1, so each of
/// its four quadrant nodes holds a cell.
fn sweep_sheet() -> Box<dyn Widget> {
    let model = openapp_model::SparseGridModel::<openapp_model::CellContent>::new();
    for r in 0..3u32 {
        for c in 0..3u32 {
            model.set_cell(openapp_model::CellAddr::new(r, c), model.new_widget_cell());
        }
    }
    Box::new(
        openapp_widgets::sheet_view(model)
            .row_axis(openapp_grid::engine::AxisMetrics::new(3, 24.0))
            .col_axis(openapp_grid::engine::AxisMetrics::new(3, 48.0))
            .frozen(openapp_grid::engine::Frozen::new(1, 1))
            .widget_cells(|addr, _, _| text(format!("w{}{}", addr.row, addr.col))),
    )
}

fn sweep_table() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::table_view(SweepTable::new())
            .cell_template(|_, _, s: &String| text(s.clone())),
    )
}

/// Card `w6-05b2-ii` — an OPEN Combobox results body with a custom renderer
/// (its rows are mounted nodes it places), mounted in flow.
fn sweep_combobox_body() -> Box<dyn Widget> {
    let body = openapp_widgets::combobox::<String>(Signal::new(String::new()))
        .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
        .option_label(|s: &String| s.clone())
        .option_renderer(|s: &String, _| Box::new(text(s.clone())))
        .fresh_body_for_test();
    body.set_open_for_test(true);
    Box::new(body)
}

/// Card `w6-05b2-ii` (F4) — an OPEN CommandPalette with a custom renderer:
/// its body places the search field and the results host, the host places
/// the mounted custom rows.
fn sweep_palette() -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::command_palette::<String>(Signal::new(true))
            .items(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
            .item_renderer(|s: &String, _| Box::new(text(s.clone()))),
    )
}

/// A roster entry's builder: one structural container, boxed.
type RosterBuild = fn() -> Box<dyn Widget>;

/// Every type with a `structural_placement` in openapp-widgets / openapp-widget,
/// built as the window root (`at_root`) or as a column's child.
fn structural_roster() -> Vec<(&'static str, RosterBuild)> {
    use openapp_widgets::{
        about_dialog, button, combobox, date_time_picker, disclosure_group, dock_area, dock_panel,
        form_dialog, modal_dialog, number_field, selectable_row, sidebar, splitter, stack,
        tab_panel, toolbar, wizard, CalendarDate, DateTime, DockLayout, DockPanelId, Splitter,
        Time, WizardPage,
    };
    vec![
        ("KanbanSurface", || {
            Box::new(
                openapp_widgets::KanbanBoard::new(Signal::new(
                    openapp_widgets::KanbanDocument::new(
                        vec![
                            openapp_widgets::KanbanColumn::new(
                                openapp_widgets::KanbanColumnId::new(1),
                                "Todo",
                            ),
                            openapp_widgets::KanbanColumn::new(
                                openapp_widgets::KanbanColumnId::new(2),
                                "Done",
                            ),
                        ],
                        vec![openapp_widgets::KanbanCard::new(
                            openapp_widgets::KanbanCardId::new(10),
                            openapp_widgets::KanbanColumnId::new(1),
                            "Review",
                        )],
                    ),
                ))
                .expect("a valid board"),
            )
        }),
        ("ScheduleSurface", || {
            Box::new(
                openapp_widgets::SchedulerView::new(
                    Signal::new(openapp_widgets::ScheduleDocument::new(vec![
                        openapp_widgets::ScheduleEvent::new(
                            openapp_widgets::ScheduleEventId::new(1),
                            "Review",
                            openapp_widgets::ScheduleRange::AllDay(
                                openapp_civil::CalendarDate::from_ymd(2026, 11, 1),
                                openapp_civil::CalendarDate::from_ymd(2026, 11, 2),
                            ),
                        ),
                    ])),
                    openapp_civil::CalendarDate::from_ymd(2026, 11, 1),
                    openapp_widgets::CivilTimeZone::named("America/Los_Angeles").unwrap(),
                )
                .expect("a valid schedule"),
            )
        }),
        ("Breadcrumb", || {
            Box::new(
                openapp_widgets::breadcrumb(
                    Signal::new(vec![
                        "Home".to_string(),
                        "One".into(),
                        "Two".into(),
                        "Current".into(),
                    ]),
                    |s| s.clone(),
                )
                .collapse_threshold(2),
            )
        }),
        ("Menu", || {
            Box::new(openapp_widgets::Menu::new(vec![
                openapp_platform_services::MenuItem::submenu(
                    openapp_platform_services::MenuDef::new(
                        "Branch",
                        vec![openapp_platform_services::MenuItem::disabled("Leaf")],
                    ),
                ),
            ]))
        }),
        ("MenuBar", || {
            Box::new(openapp_widgets::MenuBar::new(
                openapp_platform_services::MenuDef::new(
                    "Application",
                    vec![openapp_platform_services::MenuItem::submenu(
                        openapp_platform_services::MenuDef::new("File", vec![]),
                    )],
                ),
            ))
        }),
        // Observe the private title recipient through its ordinary mounted owner.
        ("MenuBarLabel", || {
            Box::new(openapp_widgets::MenuBar::new(
                openapp_platform_services::MenuDef::new(
                    "Application",
                    vec![openapp_platform_services::MenuItem::submenu(
                        openapp_platform_services::MenuDef::new("File", vec![]),
                    )],
                ),
            ))
        }),
        ("ToolbarOverflowChip", || {
            let mut bar = openapp_widgets::toolbar().width(160.0);
            for label in ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot"] {
                bar = bar.child_with_popup_builder(openapp_widgets::button(label), move || {
                    Box::new(openapp_widgets::button(label))
                });
            }
            Box::new(bar)
        }),
        ("ChipGroup", || {
            Box::new(
                openapp_widgets::ChipGroup::new(Signal::new(vec!["Alpha", "Bravo"]))
                    .chip_builder(|label| openapp_widgets::chip(*label).removable(true)),
            )
        }),
        // U4-6 A: the four owners now place a declarative PopupWhen child.
        ("Dropdown", || {
            Box::new(openapp_widgets::dropdown(Signal::new(1u8)).option(1, "First"))
        }),
        ("DatePicker", || {
            Box::new(openapp_widgets::date_picker(Signal::new(None)))
        }),
        ("ColorWell", || {
            Box::new(openapp_widgets::color_well(Signal::new(None)))
        }),
        ("MenuButton", || {
            Box::new(openapp_widgets::menu_button(
                openapp_platform_services::MenuDef::new("Actions", Vec::new()),
            ))
        }),
        ("Splitter", || {
            Box::new(Splitter::new_boxed(vec![
                (column().child(text("leading"))).into_boxed_widget(),
                (column().child(text("trailing"))).into_boxed_widget(),
            ]))
        }),
        ("Splitter", || {
            Box::new(splitter(vec![
                column().child(text("L")),
                column().child(text("R")),
            ]))
        }),
        ("Wizard", || {
            Box::new(
                wizard(Signal::new(0usize)).page(WizardPage::new("Step one", text("page body"))),
            )
        }),
        ("AboutDialog", || Box::new(about_dialog(Signal::new(true)))),
        // Launch lane B: the templates place their dialog over their whole box.
        ("Alert", || {
            Box::new(
                openapp_widgets::alert(Signal::new(true), "Saved")
                    .message("Your changes are saved."),
            )
        }),
        ("Confirm", || {
            Box::new(
                openapp_widgets::confirm(Signal::new(true), "Discard changes?")
                    .message("Your edits will be lost."),
            )
        }),
        ("Stack", || Box::new(stack().child(leaf()))),
        ("SelectableRow", || Box::new(selectable_row(text("row")))),
        ("Toolbar", || {
            Box::new(toolbar().child(button("A")).child(button("B")))
        }),
        ("Sidebar", || Box::new(sidebar(column().child(text("nav"))))),
        ("ModalDialog", || {
            Box::new(modal_dialog(
                Signal::new(true),
                column().child(text("modal body")),
            ))
        }),
        ("TabPanel", || {
            Box::new(
                tab_panel(Signal::new(0u8))
                    .tab(0u8, "One", text("body one"))
                    .tab(1u8, "Two", text("body two")),
            )
        }),
        ("DisclosureGroup", || {
            Box::new(disclosure_group("More", Signal::new(true)).body(text("disclosed")))
        }),
        // Traverse the real private header/body hosts through their public owner.
        ("DisclosureContentHost", || {
            Box::new(
                disclosure_group("More", Signal::new(true))
                    .header_widget(button("Header action"))
                    .body(text("disclosed")),
            )
        }),
        ("DateTimePicker", || {
            Box::new(date_time_picker(Signal::new(DateTime::new(
                CalendarDate::from_ymd(2026, 1, 15),
                Time::from_hms(10, 30, 0),
            ))))
        }),
        ("NumberField", || {
            Box::new(number_field(Signal::new(Some(7i32))))
        }),
        ("SearchField", || {
            Box::new(openapp_widgets::search_field(Signal::new(
                "query".to_string(),
            )))
        }),
        ("NotificationBanner", || {
            Box::new(
                openapp_widgets::notification_banner("Banner")
                    .action("Save")
                    .dismissible(true),
            )
        }),
        ("Combobox", || {
            Box::new(
                combobox::<String>(Signal::new("Bravo".to_string()))
                    .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
                    .option_label(|s: &String| s.clone()),
            )
        }),
        // w6-05b2-i: a list places its mounted rows; a row places its content.
        ("VirtualList", || {
            Box::new(openapp_widgets::virtual_list(
                openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()]),
                |s: &String, _| text(s.clone()),
            ))
        }),
        ("ColumnView", || {
            let mut model = openapp_model::MapTreeModel::new(0u32, "root".to_owned());
            model.insert_child(0, 1, "first".to_owned()).unwrap();
            model.insert_child(1, 2, "second".to_owned()).unwrap();
            Box::new(
                openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(1u32))),
            )
        }),
        ("ListView", || {
            Box::new(openapp_widgets::list_view(
                openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()]),
                |s: &String, _| text(s.clone()),
            ))
        }),
        ("ItemRow", || {
            Box::new(openapp_widgets::list_view(
                openapp_model::VecModel::from(vec!["row".to_string()]),
                |s: &String, _| text(s.clone()),
            ))
        }),
        // w6-05b2-ii: a table places its mounted rows; a row's cell container
        // places its cells at their column bands.
        ("TableView", sweep_table),
        ("TableRowCells", sweep_table),
        // w6-05b3b: a sheet with widget cells places its quadrant nodes; a
        // quadrant places its mounted cells.
        ("SheetView", sweep_sheet),
        ("SheetQuadrant", sweep_sheet),
        // w6-05b2-ii: a Combobox's results body places its mounted custom rows.
        ("ComboboxBody", sweep_combobox_body),
        // w6-05b2-ii (F4): the palette body places its field and its results
        // host; the host places the mounted custom rows.
        ("PaletteBody", sweep_palette),
        ("PaletteRows", sweep_palette),
        ("FormDialog", || {
            Box::new(form_dialog(
                Signal::new(true),
                OneField(Signal::new(String::new())),
            ))
        }),
        ("DockArea", || {
            let id: DockPanelId = openapp_widgets::DockPanelId::named("1");
            Box::new(dock_area(DockLayout::leaf(id)).panel(dock_panel(id, text("docked"))))
        }),
        ("DockPanel", || {
            Box::new(dock_panel(DockPanelId::named("2"), text("panel body")))
        }),
        // The structural presenters' protocol metadata below opens real
        // children before comparison.
        ("ToastQueue", || {
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(
                openapp_widgets::Toast::info("RTL structural notification")
                    .duration(std::time::Duration::from_secs(600)),
            );
            Box::new(queue)
        }),
        ("TooltipOverlay", || {
            let mut overlay = openapp_widgets::TooltipOverlay::new();
            overlay.set_delay(std::time::Duration::ZERO);
            Box::new(overlay)
        }),
        ("FindBar", || {
            panic!("FindBar roster uses its actual registry-installed window root")
        }),
    ]
}

#[derive(Clone, Copy)]
enum RosterSetup {
    Plain,
    Toast,
    Tooltip,
    FindBar,
}
struct TooltipOwner;
impl openapp_widget::Renderable for TooltipOwner {
    fn paint(
        &self,
        _: &mut openapp_widget::PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for TooltipOwner {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        mount.tooltip(openapp_widget::MaybeSignal::value(
            "RTL structural tooltip".to_owned(),
        ));
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 16.0,
            height: 16.0,
        }))
    }
    fn accessibility(&self) -> Option<openapp_widget::AccessibilityNode> {
        Some(
            openapp_widget::AccessibilityNode::new(openapp_a11y::AxRole::Generic)
                .with_name(Some("RTL structural hover owner".into())),
        )
    }
}
thread_local! {
    static ROSTER_SETUP: std::cell::Cell<RosterSetup> = const { std::cell::Cell::new(RosterSetup::Plain) };
    static ROSTER_BUILD: std::cell::Cell<Option<RosterBuild>> = const { std::cell::Cell::new(None) };
}

fn at_root() -> openapp_widget::build_arena::Child {
    let b = ROSTER_BUILD.with(|c| c.get()).expect("a roster build");
    if matches!(ROSTER_SETUP.with(|value| value.get()), RosterSetup::Tooltip) {
        WidgetApp::root(openapp_widgets::row().child(TooltipOwner).child(b()))
    } else {
        WidgetApp::root(b())
    }
}

fn in_a_column() -> openapp_widget::build_arena::Child {
    let b = ROSTER_BUILD.with(|c| c.get()).expect("a roster build");
    if matches!(ROSTER_SETUP.with(|value| value.get()), RosterSetup::Tooltip) {
        WidgetApp::root(
            openapp_widgets::row()
                .child(TooltipOwner)
                .child(column().child(b())),
        )
    } else {
        WidgetApp::root(column().child(b()))
    }
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L8; kind=finding; mechanism=every type with a `structural_placement` in openapp-widgets / openapp-widget (no exemption list), built as the window root and as a column's child, LTR and RTL: every node's RTL rect is the mirror of its LTR rect about its parent; RED on 2de3f34fe — TabPanel and Wizard place their children without reading the direction, and the Column cross axis keeps a hugging structural widget at the left — closed by w5-105b
#[test]
fn every_structural_container_places_its_children_at_their_mirror() {
    on_main(|| {
        let mut failures = Vec::new();
        for (name, build) in structural_roster() {
            ROSTER_BUILD.with(|c| c.set(Some(build)));
            ROSTER_SETUP.with(|value| {
                value.set(match name {
                    "ToastQueue" => RosterSetup::Toast,
                    "TooltipOverlay" => RosterSetup::Tooltip,
                    "FindBar" => RosterSetup::FindBar,
                    _ => RosterSetup::Plain,
                })
            });
            if name == "FindBar" {
                // It is window-owned, so compare its actual mounted root once;
                // do not pretend an inline Column allocation is that presenter.
                failures.extend(wrong("FindBar actual window root", at_root, Expect::Mirror));
                ROSTER_SETUP.with(|value| value.set(RosterSetup::Plain));
                continue;
            }
            failures.extend(wrong(
                &format!("{name} at the root"),
                at_root,
                Expect::Mirror,
            ));
            failures.extend(wrong(
                &format!("{name} in a column"),
                in_a_column,
                Expect::Mirror,
            ));
            ROSTER_SETUP.with(|value| value.set(RosterSetup::Plain));
        }
        assert!(
            failures.is_empty(),
            "[w5-105b] {} node(s) of a structural container not at their right-to-left place:\n{}",
            failures.len(),
            failures.join("\n")
        );
    });
}

// The census reads the declared module tree from the crate root,
// `#[cfg(test)]` modules skipped (the census `behav_22`'s structural sweep
// reads).
fn production_module_files(file: &Path, out: &mut std::collections::BTreeSet<PathBuf>) {
    fn modules(
        items: &[syn::Item],
        source_dir: &Path,
        module_dir: &Path,
        out: &mut std::collections::BTreeSet<PathBuf>,
    ) {
        for item in items {
            let syn::Item::Mod(module) = item else {
                continue;
            };
            if module.attrs.iter().any(|attr| {
                attr.path().is_ident("cfg")
                    && attr
                        .parse_args::<syn::Path>()
                        .is_ok_and(|path| path.is_ident("test"))
            }) {
                continue;
            }
            let child_dir = module_dir.join(module.ident.to_string());
            if let Some((_, children)) = &module.content {
                modules(children, &child_dir, &child_dir, out);
                continue;
            }
            let explicit = module.attrs.iter().find_map(|attr| {
                if !attr.path().is_ident("path") {
                    return None;
                }
                let syn::Meta::NameValue(meta) = &attr.meta else {
                    return None;
                };
                let syn::Expr::Lit(value) = &meta.value else {
                    return None;
                };
                let syn::Lit::Str(path) = &value.lit else {
                    return None;
                };
                Some(source_dir.join(path.value()))
            });
            let file = explicit.unwrap_or_else(|| {
                let flat = module_dir.join(format!("{}.rs", module.ident));
                if flat.exists() {
                    flat
                } else {
                    child_dir.join("mod.rs")
                }
            });
            production_module_files(&file, out);
        }
    }
    if !out.insert(file.to_owned()) {
        return;
    }
    let source = fs::read_to_string(file)
        .unwrap_or_else(|error| panic!("module {}: {error}", file.display()));
    let parsed = syn::parse_file(&source).expect("parse declared source module");
    let parent = file.parent().expect("source parent");
    let stem = file.file_stem().unwrap().to_str().unwrap();
    let module_dir = if matches!(stem, "lib" | "mod" | "main") {
        parent.to_owned()
    } else {
        parent.join(stem)
    };
    modules(&parsed.items, parent, &module_dir, out);
}

/// Every non-comment production line of `roots`, with the type whose
/// `impl … Widget for` block it sits in (`None` inside a trait); `#[cfg(test)]`
/// modules are skipped.
fn production_lines(roots: &[PathBuf]) -> Vec<(String, String, Option<String>)> {
    let mut files = std::collections::BTreeSet::new();
    for root in roots {
        production_module_files(&root.join("lib.rs"), &mut files);
    }
    let mut out = Vec::new();
    for path in files {
        let src = fs::read_to_string(&path).unwrap_or_default();
        let file = path.display().to_string();
        let mut current: Option<String> = None;
        let mut test_depth: Option<usize> = None;
        let mut depth = 0usize;
        let mut pending_cfg_test = false;
        for line in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let code = line.trim().to_string();
            if code.starts_with("#[cfg(test)]") {
                pending_cfg_test = true;
            }
            let opens = code.matches('{').count();
            let closes = code.matches('}').count();
            if pending_cfg_test && opens > 0 {
                test_depth = Some(depth);
                pending_cfg_test = false;
            }
            depth = depth + opens - closes.min(depth + opens);
            if let Some(td) = test_depth {
                if depth <= td {
                    test_depth = None;
                }
                continue;
            }
            if code.starts_with("pub trait ") || code.starts_with("trait ") {
                current = None;
            }
            if code.starts_with("impl") {
                current = code.find(" Widget for ").map(|at| {
                    code[at + " Widget for ".len()..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect()
                });
            }
            out.push((file.clone(), code, current.clone()));
        }
    }
    out
}

fn shipped_roots() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf();
    vec![
        crates.join("openapp-widgets/src"),
        crates.join("openapp-widget/src"),
    ]
}

// SEAM-TEST-TAXONOMY: cell=STRUCTURAL-PLACEMENT × L2; kind=source-shape-arm; mechanism=closed both ways: every `impl … Widget for X` with a `structural_placement` in openapp-widgets / openapp-widget is on the structural roster and every roster type has one; every `TaffyStyleContribution::FillContainer` construction that is not a transparent pass-through anchors its child by a logical or centred alignment (no physical Left / Right literal); DevTools' structural panes are printed (report only); precondition: placements and constructions are found
#[test]
fn the_roster_and_the_fills_anchors_are_closed() {
    let lines = production_lines(&shipped_roots());
    let mut placing: Vec<String> = lines
        .iter()
        .filter(|(_, code, current)| {
            code.starts_with("fn structural_placement(") && current.is_some()
        })
        .filter_map(|(_, _, current)| current.clone())
        .collect();
    placing.sort();
    placing.dedup();
    assert!(
        placing.len() >= 10,
        "precondition: the scan finds the structural placements, got {placing:?}"
    );
    let roster: Vec<&str> = structural_roster().iter().map(|(n, _)| *n).collect();
    let mut problems = Vec::new();
    for ty in &placing {
        if !roster.contains(&ty.as_str()) {
            problems.push(format!(
                "{ty} has a structural_placement but is not on the w5-105b roster"
            ));
        }
    }
    for ty in &roster {
        if !placing.iter().any(|p| p == ty) {
            problems.push(format!(
                "{ty} is on the w5-105b roster but has no structural_placement"
            ));
        }
    }
    // The fills' anchors: a FillContainer construction's anchor
    // (`.with_anchor(..)`, or `align:` in openapp-widget's own struct
    // literals) names no physical horizontal edge unless it is a transparent
    // pass-through (its child fills it; the anchor is inert).
    let mut constructions = 0;
    for (i, (file, code, current)) in lines.iter().enumerate() {
        let (align, pass_through) = if let Some(at) = code.find("TaffyStyleContribution::fill()") {
            // The constructor and its setter chain: the rest of this line, then
            // every following line that continues the chain (comment lines are blank).
            let mut chain = code[at + "TaffyStyleContribution::fill()".len()..].to_string();
            for c in lines[i + 1..]
                .iter()
                .map(|(_, c, _)| c.as_str())
                .take_while(|c| c.is_empty() || c.starts_with('.'))
            {
                chain.push_str(c);
            }
            let setters: Vec<String> = chain.split(".with_").skip(1).map(str::to_string).collect();
            let Some(align) = setters.iter().find(|c| c.starts_with("anchor(")).cloned() else {
                continue;
            };
            (
                align,
                setters.iter().any(|c| c.starts_with("pass_through(true)")),
            )
        } else if code.contains("TaffyStyleContribution::FillContainer {") {
            // The literal, up to its closing `})` / `}` (comment lines are blank).
            let block: Vec<&str> = lines[i + 1..]
                .iter()
                .map(|(_, c, _)| c.as_str())
                .take_while(|c| !(c.starts_with("})") || *c == "}" || *c == "},"))
                .collect();
            let Some(align) = block.iter().find(|c| c.starts_with("align:")) else {
                continue;
            };
            (
                (*align).to_string(),
                block.iter().any(|c| c.starts_with("pass_through: true")),
            )
        } else {
            continue;
        };
        constructions += 1;
        if !pass_through && (align.contains("Left") || align.contains("Right")) {
            problems.push(format!(
                "{} ({file}): a fill anchors its child by a physical edge: `{align}`",
                current.as_deref().unwrap_or("?")
            ));
        }
    }
    assert!(
        constructions > 0,
        "precondition: the scan finds FillContainer constructions"
    );
    // DevTools: report only (the owner's latitude).
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .to_path_buf();
    let devtools: Vec<String> = production_lines(&[crates.join("openapp-devtools/src")])
        .into_iter()
        .filter(|(_, code, current)| {
            code.starts_with("fn structural_placement(") && current.is_some()
        })
        .filter_map(|(_, _, current)| current)
        .collect();
    eprintln!("[w5-105b] DevTools structural placements (report only): {devtools:?}");
    problems.sort();
    problems.dedup();
    assert!(
        problems.is_empty(),
        "[w5-105b] {} problem(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn participation_control_rejects_missing_or_fully_collapsed_visible_children() {
    let parent = Rect::new(0.0, 0.0, 100.0, 60.0);
    let node = |hidden, rect| Node {
        name: "Child".to_string(),
        hidden,
        rect,
        parent: Some(parent),
    };
    let left = Rect::new(10.0, 5.0, 20.0, 15.0);
    let right = Rect::new(70.0, 5.0, 20.0, 15.0);
    let empty = Rect::new(0.0, 0.0, 0.0, 0.0);
    assert!(wrong_nodes(
        "live",
        &[node(false, Some(left))],
        &[node(false, Some(right))],
        Expect::Mirror
    )
    .is_empty());
    assert!(wrong_nodes(
        "horizontal layout gap",
        &[node(false, Some(Rect::new(10.0, 5.0, 20.0, 0.0)))],
        &[node(false, Some(Rect::new(70.0, 5.0, 20.0, 0.0)))],
        Expect::Mirror
    )
    .is_empty());
    assert!(!wrong_nodes(
        "wrong gap placement",
        &[node(false, Some(Rect::new(10.0, 5.0, 20.0, 0.0)))],
        &[node(false, Some(Rect::new(10.0, 5.0, 20.0, 0.0)))],
        Expect::Mirror
    )
    .is_empty());
    assert!(!wrong_nodes(
        "missing",
        &[node(false, None)],
        &[node(false, None)],
        Expect::Mirror
    )
    .is_empty());
    assert!(!wrong_nodes(
        "empty",
        &[node(false, Some(empty))],
        &[node(false, Some(empty))],
        Expect::Mirror
    )
    .is_empty());
    assert!(!wrong_nodes(
        "hidden mismatch",
        &[node(true, Some(empty))],
        &[node(false, Some(right))],
        Expect::Mirror
    )
    .is_empty());
    assert!(wrong_nodes(
        "canonically hidden",
        &[node(true, Some(empty))],
        &[node(true, Some(empty))],
        Expect::Mirror
    )
    .is_empty());
}
