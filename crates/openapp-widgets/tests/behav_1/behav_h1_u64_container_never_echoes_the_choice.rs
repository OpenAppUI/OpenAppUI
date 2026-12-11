//! **Heat 1 / U6-4 — the NS-tier container rule, all ten hosts.**
//!
//! A collection CONTAINER node is never `selected` and never echoes the chosen
//! child as its name: the selection lives on exactly one ITEM node, the
//! container carries at most a count readout in `value`. RadioGroup, ListView,
//! TableView, Tree and VirtualList already published that shape; TabPanel,
//! SegmentedControl (the P4.23 echo — overturned by the heat-1 ruling),
//! CalendarView (a constant `selected: true`), DropdownBody and ComboboxBody
//! still named or selected the container, so VoiceOver announced the active
//! tab / segment / date / option twice. The door: one
//! `collection_a11y::container_node(role, value)` (name `None`,
//! `AxState::default()`), called by all ten hosts; the runtime folds a declared
//! name and the disabled bit.
//!
//! The arms:
//! - **source (AP#15)** — every one of the ten hosts' `fn accessibility` calls
//!   `container_node`, and none of them writes `selected:`.
//! - **behavioural roster** — each host mounted with a NON-first choice made
//!   and no declared label on the container: the container's `name` is `None`
//!   and it is not selected, and exactly one item carries the selection
//!   (`selected`, or `toggled == True` for a radio option — U6-2's one
//!   "is this on" carry). VirtualList has no selection model: its container is
//!   clean and no item is selected. Invariant only, never readout text.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use common::on_main;

use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;

use openapp_a11y::__private::ax_node_to_accesskit;
use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, MapTreeModel, Selection, TableModel, VecModel};
use openapp_platform::app::AxTarget;
use openapp_platform::event::Key;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{AccessibilityNode, Sizable as _, Widget, WidgetApp};
use openapp_widgets::Accessible as _;
use openapp_widgets::{
    calendar_view, column, combobox, dropdown, list_view, radio_group, segmented_control,
    tab_panel, table_view, text, virtual_list, CalendarDate, TreeCell,
};

// ── The source arm ──────────────────────────────────────────────────────────

/// `(type, file under crates/openapp-widgets/src)` of the ten container hosts.
const HOSTS: [(&str, &str); 10] = [
    ("RadioGroup", "radio.rs"),
    ("ListView", "list_view.rs"),
    ("TableView", "table_view.rs"),
    ("Tree", "tree/widget.rs"),
    ("VirtualList", "virtual_list/widget.rs"),
    ("TabPanel", "tab_panel.rs"),
    ("SegmentedControl", "segmented_control/mod.rs"),
    ("CalendarView", "calendar_view.rs"),
    ("DropdownBody", "dropdown.rs"),
    ("ComboboxBody", "combobox.rs"),
];

fn uncommented(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The body of `fn accessibility(` inside `impl … Widget for <ty>` (the first
/// one after that impl header), brace-matched; `None` if absent.
fn accessibility_body(code: &str, ty: &str) -> Option<String> {
    let header = code.match_indices("Widget for ").find_map(|(at, _)| {
        let rest = &code[at + "Widget for ".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        (name == ty).then_some(at)
    })?;
    let at = header + code[header..].find("fn accessibility(")?;
    let open = at + code[at..].find('{')?;
    let mut depth = 0usize;
    for (i, c) in code[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(code[open..open + i + 1].to_string());
                }
            }
            _ => {}
        }
    }
    None
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=structural; mechanism=each of the ten collection hosts' accessibility() builds its container through collection_a11y::container_node and writes no selected: — one NS-tier container door
#[test]
fn every_container_host_uses_the_one_container_door() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut findings = Vec::new();
    for (ty, file) in HOSTS {
        let code = uncommented(&std::fs::read_to_string(src.join(file)).unwrap());
        match accessibility_body(&code, ty) {
            None => findings.push(format!(
                "src/{file}: no `fn accessibility` in `impl Widget for {ty}` (fixture)"
            )),
            Some(body) => {
                if !body.contains("container_node(") {
                    findings.push(format!("src/{file}: {ty}::accessibility does not build its node with `container_node`"));
                }
                if body.contains("selected:") {
                    findings.push(format!(
                        "src/{file}: {ty}::accessibility writes `selected:` on the container"
                    ));
                }
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[U6-4 source]\n{}",
        findings.join("\n")
    );
}

// ── The behavioural roster ──────────────────────────────────────────────────

const WIN: Size = Size {
    width: 520.0,
    height: 560.0,
};
const ROWS: usize = 6;

fn labels() -> Vec<String> {
    (0..ROWS).map(|i| format!("row {i}")).collect()
}

#[derive(Clone)]
struct Names {
    columns: Rc<Vec<ColumnSpec<u8>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}
impl TableModel for Names {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        ROWS
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        labels().get(row).cloned()
    }
}
impl openapp_model::ModelPublisher for Names {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

struct Host {
    ty: &'static str,
    build: fn() -> Box<dyn Widget>,
    open: fn(&mut HeadlessHarness<WidgetApp>),
    /// `false` only for VirtualList (no selection model).
    selects: bool,
}

fn already_open(_: &mut HeadlessHarness<WidgetApp>) {}

fn roster() -> Vec<Host> {
    vec![
        Host {
            ty: "RadioGroup",
            build: || {
                Box::new(
                    radio_group(Signal::new(2usize))
                        .option(0, "One")
                        .option(1, "Two")
                        .option(2, "Three"),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "ListView",
            build: || {
                let sel = Signal::new(Selection::default());
                sel.update(|s| s.click("row 2".to_string()));
                Box::new(
                    list_view(Rc::new(VecModel::from(labels())), |s: &String, _| {
                        text(s.clone())
                    })
                    .selection(sel, |s: &String| s.clone())
                    .height(200.0),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "TableView",
            build: || {
                let model = Names {
                    columns: Rc::new(vec![ColumnSpec::new(
                        0,
                        "Name".to_string(),
                        ColumnWidth::Fixed(160.0),
                    )]),
                    notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
                };
                let sel = Signal::new(Selection::default());
                sel.update(|s| s.click("row 2".to_string()));
                Box::new(
                    table_view(model)
                        .selection(sel, |row| {
                            row.model().cell(row.index(), 0).unwrap_or_default()
                        })
                        .cell_template(|_, _, name: &String| text(name.clone()))
                        .height(200.0),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "Tree",
            build: || {
                let mut model = MapTreeModel::new(0u32, "root".to_owned());
                for id in 1..=ROWS as u32 {
                    model.insert_child(0, id, format!("row {id}")).unwrap();
                }
                let sel = Signal::new(Selection::default());
                sel.update(|s| s.click(3u32));
                Box::new(
                    openapp_widgets::tree(model, TreeCell::display)
                        .expanded(Signal::new(HashSet::from([0u32])))
                        .selection(sel)
                        .height(200.0),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "VirtualList",
            build: || {
                Box::new(
                    virtual_list(openapp_model::RangeModel::new(0..ROWS), |i: &usize, _| {
                        text(format!("row {i}"))
                    })
                    .height(200.0),
                )
            },
            open: already_open,
            selects: false,
        },
        Host {
            ty: "TabPanel",
            build: || {
                Box::new(
                    tab_panel(Signal::new(1u8))
                        .tab(0u8, "One", text("a"))
                        .tab(1u8, "Two", text("b"))
                        .tab(2u8, "Three", text("c")),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "SegmentedControl",
            build: || {
                Box::new(
                    segmented_control(Signal::new(2u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B")
                        .segment(2u8, "C"),
                )
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "CalendarView",
            build: || {
                Box::new(calendar_view(Signal::new(CalendarDate::from_ymd(
                    2026, 1, 15,
                ))))
            },
            open: already_open,
            selects: true,
        },
        Host {
            ty: "DropdownBody",
            build: || {
                let mut d = dropdown(Signal::new(2usize)).accessibility_label("Choice");
                for k in 0..ROWS {
                    d = d.option(k, format!("row {k}"));
                }
                Box::new(d)
            },
            open: |h| {
                h.click_label("Choice");
                h.tick_until_idle();
            },
            selects: true,
        },
        Host {
            ty: "ComboboxBody",
            build: || {
                Box::new(
                    combobox::<String>(Signal::new(String::new()))
                        .options(Signal::new(labels()))
                        .option_label(|s: &String| s.clone())
                        .min_chars_to_open(0)
                        .accessibility_label("Find"),
                )
            },
            open: |h| {
                h.click_label("Find");
                h.tick_until_idle();
                let _ = h.press_key(Key::ArrowDown);
                let _ = h.press_key(Key::ArrowDown);
                h.tick_until_idle();
            },
            selects: true,
        },
    ]
}

/// The item carries the selection: `selected`, or a radio's `toggled == True`.
fn item_selected(node: &AccessibilityNode) -> bool {
    let ak = ax_node_to_accesskit(node);
    ak.is_selected() == Some(true) || ak.toggled() == Some(accesskit::Toggled::True)
}

// SEAM-TEST-TAXONOMY: cell=D7 × L4; kind=behavioural; mechanism=each of the ten collection hosts, mounted with a non-first choice and no declared container label, publishes a container with no name and no selected bit, and exactly one item carrying the selection (VirtualList, which has no selection model: none)
#[test]
fn no_container_names_or_selects_the_choice_and_one_item_carries_it() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut findings = Vec::new();
        for host in roster() {
            let build = host.build;
            let app = WidgetApp::new(move || WidgetApp::root(column().child_boxed(build())));
            let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
                .unpainted()
                .install(app);
            h.tick_until_idle();
            (host.open)(&mut h);
            let hits = h.ax_hits();
            let container = {
                let rt = h.app().runtime(WindowId::MAIN).expect("main runtime");
                let arena = rt.arena();
                hits.iter().find_map(|hit| match hit.target {
                    AxTarget::Widget(id)
                        if arena.get(id).is_some_and(|w| w.type_name() == host.ty) =>
                    {
                        Some((id, hit.node.clone()))
                    }
                    _ => None,
                })
            };
            let Some((id, node)) = container else {
                findings.push(format!(
                    "{}: no container node published (fixture)",
                    host.ty
                ));
                continue;
            };
            if let Some(name) = &node.name {
                findings.push(format!(
                    "{}: the container is named {name:?} (it echoes the choice)",
                    host.ty
                ));
            }
            if node.state.selected {
                findings.push(format!("{}: the container claims `selected`", host.ty));
            }
            let items: Vec<&AccessibilityNode> = hits
                .iter()
                .filter(|hit| matches!(hit.target, AxTarget::Item { owner, .. } if owner == id))
                .map(|hit| &hit.node)
                .collect();
            let chosen = items.iter().filter(|n| item_selected(n)).count();
            let want = usize::from(host.selects);
            if items.is_empty() {
                findings.push(format!("{}: no item nodes published (fixture)", host.ty));
            } else if chosen != want {
                findings.push(format!(
                    "{}: {chosen} of {} item(s) carry the selection, want {want}",
                    host.ty,
                    items.len()
                ));
            }
        }
        assert!(
            findings.is_empty(),
            "[U6-4 roster]\n{}",
            findings.join("\n")
        );
    });
}
