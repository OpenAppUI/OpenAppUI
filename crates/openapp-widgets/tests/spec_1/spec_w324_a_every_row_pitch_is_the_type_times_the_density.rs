//! **w3-24 — a row's height is its resolved type × the density.**
//!
//! Every list row, popup row and bar of the stock widgets used to take its
//! height from a constant (`DEFAULT_LIST_ROW_HEIGHT` 24, Table / Tree 22,
//! the Palette's 28, `MENU_BAR_STRIP_HEIGHT` 28, SegmentedControl's
//! ControlSize table, the Combobox / Dropdown 24, ColumnView 22, SheetView 20,
//! ReorderableColumn 28, ColorWell's none row 22) or from a host-private
//! formula (`type + 11`, `max(label + 9, 22)`). Today's ratio of pitch to type
//! is 1.69–2.0 depending on the host (65's sheet,
//! `docs/build/style-axes/reports/w3-24-density/`). A theme with a larger type
//! clipped some rows and not others; a row part's type size moved the paint
//! but not the band (w5-82's addendum).
//!
//! OWNER RULING (2026-10-02, "1.8"): a row's height is its RESOLVED row type
//! (the cascade AND the row's part) × the density — compact / regular /
//! comfortable = 1.6 / 1.8 / 2.0 — rounded to whole logical px, for every row
//! host, the bars included. Small rows (13): Table, Tree, ColumnView, Menu,
//! Combobox, Dropdown, ColorWell's none row, SheetView. Body rows (14):
//! ListView, CommandPalette, ReorderableColumn, SegmentedControl, MenuBar.
//! Heading bar (24): the Toolbar (card api-tuning-consts — its retired
//! `DEFAULT_TOOLBAR_HEIGHT` 44 became the heading row pitch, 43 at regular).
//!
//! RED on the w5-160 merge: the constants answer, not the type; a scoped
//! ramp and a row part leave the frozen hosts where they were; the constants
//! are still in the source.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_a11y::AxRole;
use openapp_geo::{Point, Rect, Size};
use openapp_model::{
    CellAddr, CellContent, CellValue, ColumnSpec, ColumnWidth, MapTreeModel, Notifier,
    SparseGridModel, TableChange, TableModel, VecModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Density, ThemeSpec, TypeScale};
use openapp_widget::{InkSurfaceStyle, Sizable, Widget, WidgetApp};
use openapp_widgets::Accessible as _;

use crate::common::on_main;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};
const LABELS: [&str; 3] = ["alpha", "bravo", "charlie"];

/// A host builder.
type Build = fn() -> Box<dyn Widget>;
/// A theme-scope wrapper around a mounted host.
type Wrap = fn(Box<dyn Widget>) -> Box<dyn Widget>;

/// The type step a host's rows shape at (the owner's table).
#[derive(Copy, Clone, Debug)]
enum Step {
    Small,
    Body,
    /// The heading step — the Toolbar's band (card api-tuning-consts).
    Heading,
    /// A CONTENT row (SheetView's cells): its type is the content size — the
    /// stock Small value, never the scoped type ramp (a model value takes no
    /// chrome ramp; `conf_style_token_matrix_sweep` pins that side).
    Content,
}

impl Step {
    fn of(self, scale: &TypeScale) -> f32 {
        match self {
            Step::Small => scale.small,
            Step::Body => scale.body,
            Step::Heading => scale.heading,
            Step::Content => TypeScale::baseline().small,
        }
    }
}

/// How a host's row height is read off the PUBLISHED tree.
#[derive(Copy, Clone)]
enum Measure {
    /// The distance between two consecutive rows' tops (by announced label).
    Pitch(&'static str, &'static str),
    /// The height of the first node with this role (a bar).
    Height(AxRole),
    /// The height of the node announced as this catalog word.
    LabelHeight(&'static str),
    /// The laid-out height of the host itself (a bar that publishes no node):
    /// the committed box of the window column's first child.
    BoxHeight,
    /// How much the first node with this role grows when the host shows ONE
    /// more row (`grown` builds it with one more row): a host whose rows
    /// publish no node of their own (the CommandPalette's result rows).
    Growth(AxRole, fn() -> Box<dyn Widget>),
}

/// One row host: how to build it, how to open it (a popup), how to measure it.
struct Host {
    name: &'static str,
    step: Step,
    build: fn() -> Box<dyn Widget>,
    open: Option<fn(&mut HeadlessHarness<WidgetApp>)>,
    measure: Measure,
}

fn letters_tree() -> MapTreeModel<u32, String> {
    let mut model = MapTreeModel::new(0u32, "root".to_owned());
    for (i, label) in LABELS.iter().enumerate() {
        model
            .insert_child(0, i as u32 + 1, (*label).to_owned())
            .unwrap();
    }
    model
}

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Name,
}

/// A one-column table over the labels.
#[derive(Clone)]
struct Letters {
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Rc<Notifier<TableChange>>,
}

impl Letters {
    fn new() -> Self {
        Self {
            columns: Rc::new(vec![ColumnSpec::new(
                Col::Name,
                "Name",
                ColumnWidth::Fixed(160.0),
            )]),
            notifier: Rc::new(Notifier::new()),
        }
    }
}

impl TableModel for Letters {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        LABELS.len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<String> {
        LABELS.get(row).map(|l| (*l).to_owned())
    }
}

impl openapp_model::ModelPublisher for Letters {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        (*self.notifier).clone()
    }
}

fn labels() -> Vec<String> {
    LABELS.iter().map(|l| (*l).to_owned()).collect()
}

fn menu_def() -> MenuDef {
    MenuDef::new("File", LABELS.iter().map(|l| MenuItem::item(*l, None, "u48.fixture.crates.openapp-widgets.tests.spec_1.spec_w324_a_every_row_pitch_is_the_type_times_the_density.rs:166", openapp_signals::Event::new())).collect())
}

/// A real press at the centre of the first node with `role` (a popup trigger).
fn press_role(h: &mut HeadlessHarness<WidgetApp>, role: AxRole) {
    let b = h
        .ax_hits()
        .into_iter()
        .find(|hit| hit.node.role == role)
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("setup: no {role:?} trigger with bounds"));
    let pos = Point::new(
        b.origin.x + b.size.width * 0.5,
        b.origin.y + b.size.height * 0.5,
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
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
}

fn open_combobox(h: &mut HeadlessHarness<WidgetApp>) {
    press_role(h, AxRole::ComboBox);
}

fn open_color_well(h: &mut HeadlessHarness<WidgetApp>) {
    press_role(h, AxRole::ColorWell);
}

fn hosts() -> Vec<Host> {
    vec![
        Host {
            name: "ListView",
            step: Step::Body,
            build: || {
                Box::new(
                    openapp_widgets::list_view(VecModel::from(labels()), |l: &String, _| {
                        openapp_widgets::text(l.clone())
                    })
                    .height(300.0),
                )
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "TableView",
            step: Step::Small,
            build: || {
                Box::new(
                    openapp_widgets::table_view(Letters::new())
                        .cell_template(|_row, _col, item: &String| {
                            openapp_widgets::text(item.clone())
                        })
                        .accessibility_label("Letters")
                        .height(300.0),
                )
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "Tree",
            step: Step::Small,
            build: || {
                Box::new(
                    openapp_widgets::Tree::new(letters_tree(), openapp_widgets::TreeCell::display)
                        .expanded(Signal::new(HashSet::from([0u32])))
                        .accessibility_label("Letters")
                        .height(300.0),
                )
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "ColumnView",
            step: Step::Small,
            build: || {
                Box::new(
                    openapp_widgets::column_view(
                        letters_tree(),
                        openapp_widgets::TreeCell::display,
                    )
                    .height(300.0),
                )
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "Menu",
            step: Step::Small,
            build: || Box::new(openapp_widgets::Menu::from_def(menu_def())),
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "Combobox (popup rows)",
            step: Step::Small,
            build: || {
                Box::new(
                    openapp_widgets::Combobox::new(Signal::new(String::new()))
                        .options(Signal::new(labels()))
                        .option_label(|s: &String| s.clone()),
                )
            },
            open: Some(open_combobox),
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "Dropdown (popup rows)",
            step: Step::Small,
            build: || {
                // "charlie" selected: the trigger announces its value, so a
                // selected "alpha" would answer the trigger's top, not the row's.
                Box::new(
                    openapp_widgets::dropdown(Signal::new(2u8)).options(
                        LABELS
                            .iter()
                            .enumerate()
                            .map(|(i, l)| (i as u8, (*l).to_owned().into()))
                            .collect(),
                    ),
                )
            },
            open: Some(open_combobox),
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "ColorWell (the none row)",
            step: Step::Small,
            build: || Box::new(openapp_widgets::color_well(Signal::new(None))),
            open: Some(open_color_well),
            measure: Measure::LabelHeight("color-picker-no-color"),
        },
        Host {
            name: "SheetView",
            step: Step::Content,
            build: || {
                let model = SparseGridModel::new();
                for (row, label) in LABELS.iter().enumerate() {
                    model.set_cell(
                        CellAddr::new(row as u32, 0),
                        CellContent::Value(CellValue::Text((*label).into())),
                    );
                }
                Box::new(openapp_widgets::sheet_view(model))
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "CommandPalette (result rows)",
            step: Step::Body,
            build: || {
                Box::new(
                    openapp_widgets::command_palette::<String>(Signal::new(true))
                        .items(Signal::new(labels()[..2].to_vec())),
                )
            },
            open: None,
            measure: Measure::Growth(AxRole::ListBox, || {
                Box::new(
                    openapp_widgets::command_palette::<String>(Signal::new(true))
                        .items(Signal::new(labels())),
                )
            }),
        },
        Host {
            name: "ReorderableColumn",
            step: Step::Body,
            build: || {
                Box::new(openapp_widgets::reorderable_column(
                    Signal::new(vec![0u32, 1, 2]),
                    |x: &u32| *x,
                    |x: &u32| openapp_widgets::text(LABELS[*x as usize]),
                ))
            },
            open: None,
            measure: Measure::Pitch("alpha", "bravo"),
        },
        Host {
            name: "SegmentedControl",
            step: Step::Body,
            build: || {
                Box::new(
                    openapp_widgets::segmented_control(Signal::new(0u8))
                        .segment(0u8, "alpha")
                        .segment(1u8, "bravo"),
                )
            },
            open: None,
            measure: Measure::Height(AxRole::TabList),
        },
        Host {
            name: "MenuBar",
            step: Step::Body,
            build: || {
                Box::new(openapp_widgets::MenuBar::new(MenuDef::new(
                    "App",
                    vec![MenuItem::Submenu(menu_def())],
                )))
            },
            open: None,
            measure: Measure::BoxHeight,
        },
        // Card api-tuning-consts: the stock toolbar band is the heading row
        // pitch.
        Host {
            name: "Toolbar",
            step: Step::Heading,
            build: || Box::new(openapp_widgets::toolbar().child(openapp_widgets::button("Bold"))),
            open: None,
            measure: Measure::BoxHeight,
        },
    ]
}

/// `key`'s value in the bundled en-US catalog (the oracle is the file).
fn catalog_word(key: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("i18n")
        .join("en-US")
        .join("widgets.ftl");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == key).then(|| v.trim().to_string())
        })
        .unwrap_or_else(|| panic!("the en-US catalog has no `{key}`"))
}

fn bounds_of(h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<Rect> {
    h.ax_hits()
        .into_iter()
        .find(|a| a.announced_label.as_deref() == Some(label))
        .and_then(|a| a.bounds)
}

/// `build` mounted (under `wrap`, in a window column) and opened.
fn mount(
    build: fn() -> Box<dyn Widget>,
    open: Option<fn(&mut HeadlessHarness<WidgetApp>)>,
    wrap: fn(Box<dyn Widget>) -> Box<dyn Widget>,
) -> HeadlessHarness<WidgetApp> {
    let app =
        WidgetApp::new(move || WidgetApp::root(openapp_widgets::column().child(wrap(build()))));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if let Some(open) = open {
        open(&mut h);
    }
    h
}

fn role_height(h: &HeadlessHarness<WidgetApp>, role: AxRole) -> Option<f32> {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.node.role == role)
        .and_then(|hit| hit.bounds)
        .map(|b| b.size.height)
}

/// The host's row height as PUBLISHED, mounted under `wrap`.
fn measured(host: &Host, wrap: fn(Box<dyn Widget>) -> Box<dyn Widget>) -> Result<f32, String> {
    let h = mount(host.build, host.open, wrap);
    match host.measure {
        Measure::Pitch(a, b) => match (bounds_of(&h, a), bounds_of(&h, b)) {
            (Some(ra), Some(rb)) => Ok(rb.origin.y - ra.origin.y),
            _ => Err(format!("no published rows {a:?} / {b:?} with bounds")),
        },
        Measure::Height(role) => {
            role_height(&h, role).ok_or_else(|| format!("no published {role:?} with bounds"))
        }
        Measure::Growth(role, grown) => {
            let more = mount(grown, host.open, wrap);
            match (role_height(&h, role), role_height(&more, role)) {
                (Some(a), Some(b)) => Ok(b - a),
                _ => Err(format!("no published {role:?} with bounds")),
            }
        }
        Measure::BoxHeight => {
            let rt = h
                .app()
                .runtime(h.window_id())
                .expect("the window's runtime");
            let root = rt.root().expect("a root");
            let mut kids = Vec::new();
            rt.arena()
                .get(root)
                .expect("the root column")
                .children(&mut kids);
            let first = *kids.first().ok_or("the window column has no child")?;
            rt.bounds_snapshot_for_test()
                .into_iter()
                .find(|(id, _)| *id == first)
                .map(|(_, r)| r.size.height)
                .ok_or_else(|| "the host has no committed box".to_owned())
        }
        Measure::LabelHeight(key) => {
            let word = catalog_word(key);
            bounds_of(&h, &word)
                .map(|b| b.size.height)
                .ok_or_else(|| format!("no published {word:?} row with bounds"))
        }
    }
}

fn plain(w: Box<dyn Widget>) -> Box<dyn Widget> {
    w
}

fn ramp_x1_5(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(openapp_widgets::with_theme(
        ThemeSpec::light().with_type_scale(scaled(1.5)),
        w,
    ))
}

fn compact(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(openapp_widgets::with_theme(
        ThemeSpec::light().with_density(Density::compact()),
        w,
    ))
}

fn comfortable(w: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(openapp_widgets::with_theme(
        ThemeSpec::light().with_density(Density::comfortable()),
        w,
    ))
}

fn scaled(k: f32) -> TypeScale {
    let base = TypeScale::baseline();
    TypeScale::baseline()
        .with_caption(base.caption * k)
        .with_small(base.small * k)
        .with_body(base.body * k)
        .with_title(base.title * k)
        .with_heading(base.heading * k)
}

/// The owner's rule: round(type × factor), logical px.
fn pitch(row_type: f32, factor: f32) -> f32 {
    (row_type * factor).round()
}

fn sweep(
    wrap: fn(Box<dyn Widget>) -> Box<dyn Widget>,
    scale: TypeScale,
    factor: f32,
) -> Vec<String> {
    let mut problems = Vec::new();
    for host in hosts() {
        let want = pitch(host.step.of(&scale), factor);
        match measured(&host, wrap) {
            Ok(got) if (got - want).abs() < 0.01 => {}
            Ok(got) => problems.push(format!(
                "{} ({:?} {} px): a row is {got} px, not round({} × {factor}) = {want}",
                host.name,
                host.step,
                host.step.of(&scale),
                host.step.of(&scale)
            )),
            Err(why) => problems.push(format!("{}: {why}", host.name)),
        }
    }
    problems
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=finding; mechanism=every stock row host mounted alone at the default theme (density regular): its published row pitch — the distance between two consecutive rows, a bar's height, the none row's height — is round(its row type × 1.8) (Small 13 → 23, Body 14 → 25); RED on the w5-160 merge — the constants and the host formulas answer (24 / 22 / 22 / 24 / 24 / 24 / 22 / 20 / 28 / 28 / 28 / 28)
#[test]
fn every_row_host_pitches_its_row_type_times_1_8() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let problems = sweep(plain, TypeScale::baseline(), 1.8);
        assert!(
            problems.is_empty(),
            "[w3-24] {} row host(s) off the rule:\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=finding; mechanism=every stock row host mounted under a theme scope whose type ramp is ×1.5: its row pitch grows to round(row type × 1.5 × 1.8) — the type reaches every row band; RED on the w5-160 merge — the constant hosts do not grow and the formula hosts grow by their own private ratio
#[test]
fn a_scoped_type_ramp_grows_every_row_host_by_the_same_rule() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let problems = sweep(ramp_x1_5, scaled(1.5), 1.8);
        assert!(
            problems.is_empty(),
            "[w3-24] {} row host(s) off the rule under a ×1.5 ramp:\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=finding; mechanism=a theme scope's density moves every stock row host by the one rule — compact pitches round(type × 1.6) (Small 13 → 21, Body 14 → 22), comfortable round(type × 2.0) (26 / 28) — and nothing else: a Button, a Checkbox and a TextField keep their regular-density heights; added at the fix (the density token did not exist on the w5-160 merge)
#[test]
fn the_density_moves_every_row_host_and_nothing_else() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut problems = sweep(compact, TypeScale::baseline(), Density::compact().row);
        problems.extend(sweep(
            comfortable,
            TypeScale::baseline(),
            Density::comfortable().row,
        ));
        let others: [(&str, AxRole, Build); 3] = [
            ("Button", AxRole::Button, || {
                Box::new(openapp_widgets::button("OK"))
            }),
            ("Checkbox", AxRole::Checkbox, || {
                Box::new(openapp_widgets::checkbox("Remember", Signal::new(false)))
            }),
            ("TextField", AxRole::TextField, || {
                Box::new(openapp_widgets::text_field_bound(Signal::new(String::new())).build())
            }),
        ];
        for (name, role, build) in others {
            let height = |wrap: Wrap| role_height(&mount(build, None, wrap), role);
            let regular = height(plain);
            for (density, wrap) in [("compact", compact as Wrap), ("comfortable", comfortable)] {
                let moved = height(wrap);
                if regular.is_none() || moved != regular {
                    problems.push(format!("{name}: {density} density answers {moved:?}, regular {regular:?} — the density is the rows' only"));
                }
            }
        }
        assert!(
            problems.is_empty(),
            "[w3-24] {} density finding(s):\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=finding; mechanism=a row PART's type size reaches its host's row band (w5-82's addendum): a Menu whose row part sets 20 px, a SheetView whose cell part sets 20 px, a Tree whose declared size is 20 px each pitch round(20 × 1.8) = 36; RED on the w5-160 merge — Menu's part moves only the paint (25.857 px rows), SheetView keeps its 20 px constant
#[test]
fn a_row_parts_type_moves_its_hosts_pitch() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        use openapp_widgets::Styled as _;
        let parts: [(&str, Build); 3] = [
            ("Menu (row part)", || {
                Box::new(
                    openapp_widgets::Menu::from_def(menu_def())
                        .row_style(InkSurfaceStyle::new().font_size(20.0)),
                )
            }),
            ("SheetView (cell part)", || {
                let model = SparseGridModel::new();
                for (row, label) in LABELS.iter().enumerate() {
                    model.set_cell(
                        CellAddr::new(row as u32, 0),
                        CellContent::Value(CellValue::Text((*label).into())),
                    );
                }
                Box::new(
                    openapp_widgets::sheet_view(model)
                        .cell_style(InkSurfaceStyle::new().font_size(20.0)),
                )
            }),
            ("Tree (declared size)", || {
                Box::new(
                    openapp_widgets::Tree::new(letters_tree(), openapp_widgets::TreeCell::display)
                        .expanded(Signal::new(HashSet::from([0u32])))
                        .accessibility_label("Letters")
                        .font_size(20.0)
                        .height(400.0),
                )
            }),
        ];
        let mut problems = Vec::new();
        for (name, build) in parts {
            let host = Host {
                name,
                step: Step::Small,
                build,
                open: None,
                measure: Measure::Pitch("alpha", "bravo"),
            };
            match measured(&host, plain) {
                Ok(got) if (got - pitch(20.0, 1.8)).abs() < 0.01 => {}
                Ok(got) => problems.push(format!(
                    "{name}: a 20 px row is {got} px, not round(20 × 1.8) = {}",
                    pitch(20.0, 1.8)
                )),
                Err(why) => problems.push(format!("{name}: {why}")),
            }
        }
        assert!(
            problems.is_empty(),
            "[w3-24] {} row part(s) do not reach the band:\n{}",
            problems.len(),
            problems.join("\n")
        );
    });
}

/// `(source file under crates/, constant)` — the frozen row heights / row type
/// sizes the ruling deletes onto `row_pitch`.
const FROZEN: &[(&str, &str)] = &[
    (
        "openapp-widgets/src/list_view.rs",
        "DEFAULT_LIST_ROW_HEIGHT",
    ),
    ("openapp-widgets/src/table_view.rs", "DEFAULT_ROW_HEIGHT"),
    (
        "openapp-widgets/src/virtual_list/widget.rs",
        "DEFAULT_ROW_HEIGHT",
    ),
    ("openapp-widgets/src/tree/widget.rs", "DEFAULT_ROW_HEIGHT"),
    ("openapp-widgets/src/column_view.rs", "COLUMN_ROW_HEIGHT"),
    (
        "openapp-widgets/src/column_view.rs",
        "COLUMN_LABEL_FONT_SIZE",
    ),
    ("openapp-widgets/src/menu_widget.rs", "MENU_ITEM_ROW_HEIGHT"),
    ("openapp-widgets/src/menu_widget.rs", "MENU_ROW_V_PAD"),
    ("openapp-widgets/src/combobox.rs", "ROW_HEIGHT"),
    ("openapp-widgets/src/combobox.rs", "ROW_FONT_SIZE"),
    ("openapp-widgets/src/dropdown.rs", "ROW_HEIGHT"),
    ("openapp-widgets/src/dropdown.rs", "ROW_FONT_SIZE"),
    (
        "openapp-widgets/src/command_palette.rs",
        "RESULT_ROW_HEIGHT",
    ),
    ("openapp-widgets/src/sheet_view.rs", "DEFAULT_ROW_HEIGHT"),
    ("openapp-widgets/src/sheet_view.rs", "CELL_FONT_SIZE"),
    (
        "openapp-widgets/src/reorderable_column.rs",
        "DEFAULT_ROW_HEIGHT",
    ),
    ("openapp-widgets/src/color_picker.rs", "NONE_ROW_HEIGHT"),
    ("openapp-widget/src/lib.rs", "MENU_BAR_STRIP_HEIGHT"),
    ("openapp-widgets/src/toolbar.rs", "DEFAULT_TOOLBAR_HEIGHT"),
];

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=source-shape-arm; mechanism=no row host declares a frozen row height or row type const (the ruling's list: the List / Table / Tree / ColumnView / Menu / Combobox / Dropdown / Palette / SheetView / ReorderableColumn / none-row heights, MENU_BAR_STRIP_HEIGHT, the row font consts) and SegmentedControl's ControlSize answers no height pair; the one rule exists — openapp-style `defaults::row_pitch` over a `Density` on the theme; RED on the w5-160 merge — every constant is declared, no row_pitch, no Density
#[test]
fn no_row_host_keeps_a_frozen_row_height() {
    let crates = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let read = |file: &str| {
        std::fs::read_to_string(crates.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
    };
    let mut problems = Vec::new();
    for (file, name) in FROZEN {
        let src = read(file);
        let lexed = xtask::walk::lex(&src).expect("source-presence input must lex");
        let declared = lexed.without_comments().lines().any(|l| {
            let t = l.trim_start();
            t.starts_with(&format!("const {name}:"))
                || t.starts_with(&format!("pub const {name}:"))
                || t.starts_with(&format!("pub(crate) const {name}:"))
        });
        if declared {
            problems.push(format!("{file}: `{name}` — a frozen row height / row type; the row's pitch is `row_pitch(resolved row type, density)`"));
        }
    }
    let seg = read("openapp-widgets/src/segmented_control/mod.rs");
    if seg.contains("ControlSize::Medium => (28.0") || seg.contains("ControlSize::Small => (24.0") {
        problems.push("openapp-widgets/src/segmented_control/mod.rs: the ControlSize height table — its heights are the type step × density".to_owned());
    }
    let defaults = read("openapp-style/src/defaults.rs");
    if !defaults.contains("pub fn row_pitch(") {
        problems.push(
            "openapp-style/src/defaults.rs: no `pub fn row_pitch(..)` — the one pure rule"
                .to_owned(),
        );
    }
    let theme = read("openapp-style/src/theme.rs");
    let table = read("openapp-style/src/theme_tokens.rs");
    if !theme.contains("pub struct Density") || !table.contains("        density: Density {") {
        problems.push("openapp-style/src/theme.rs: no `Density` token on `Theme`".to_owned());
    }
    assert!(
        problems.is_empty(),
        "[w3-24] {} frozen row height(s) / missing rule:\n{}",
        problems.len(),
        problems.join("\n")
    );
}
