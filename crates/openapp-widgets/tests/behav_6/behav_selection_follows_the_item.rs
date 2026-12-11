//! ===========================================================================
//! **A collection's selection follows the ITEM, not the row position**
//! (card `w5-24`).
//! ===========================================================================
//!
//! `ListView` and `TableView` kept their selection as row positions: a
//! reorder or an insert above the selected row silently moved the selection
//! onto another item, and deleting the selected item moved it onto whatever
//! row the clamp landed on. Ruled: a selection is keyed by the model's stable
//! key, so
//!
//! * a moved or shifted item stays selected (the highlight and the AX
//!   `selected` state follow it);
//! * a deleted item drops out of the selection — no jump to another row (and
//!   so no phantom selection: a key the model no longer has is never
//!   selected);
//! * an arrow key REPLACES the selection in every mode (native list
//!   behaviour) — in `Multiple` mode it toggled rows in.
//!
//! Real runtime, real input: rows are selected by clicking them, and the
//! observable is the published accessibility tree (which item is
//! `selected`, by its name-from-content label). The one API the witness
//! touches is the setup: a list binds its selection with a key (an unbound
//! list has no item identity to follow — its selection names row positions).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::{
    ColumnSpec, ColumnWidth, Selection, SelectionMode, TableChange, TableModel, VecModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxTarget, Key};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, list_view, table_view, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};
const ROW_H: f32 = 24.0;

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(column().child(build())))
        .theme(Signal::new(Theme::light()));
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

/// Card `w6-05b2-ii` (F7 / ruling 3) — a row item carries no name of its own:
/// its mounted content (a list row's text, a table row's cells) is its AX
/// descendants and names it. The content (by its AX names) that stands on a
/// selected row item.
fn selected_labels(h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
    let hits = h.ax_hits();
    let rows: Vec<openapp_geo::Rect> = hits
        .iter()
        .filter(|hit| matches!(hit.target, AxTarget::Item { .. }) && hit.node.state.selected)
        .filter_map(|hit| hit.bounds)
        .collect();
    hits.iter()
        .filter(|hit| matches!(hit.target, AxTarget::Widget(_)))
        .filter(|hit| {
            hit.bounds.is_some_and(|b| {
                let centre = Point::new(
                    b.origin.x + b.size.width / 2.0,
                    b.origin.y + b.size.height / 2.0,
                );
                rows.iter().any(|row| row.contains(centre))
            })
        })
        .filter_map(|hit| hit.node.name.clone())
        .collect()
}

fn list_model(items: &[&str]) -> Rc<VecModel<String>> {
    Rc::new(
        items
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into(),
    )
}

fn mount_list(model: &Rc<VecModel<String>>, mode: SelectionMode) -> HeadlessHarness<WidgetApp> {
    let model = Rc::clone(model);
    mount(move || {
        Box::new(
            // The selection is keyed by the item (the letter).
            list_view(Rc::clone(&model), |s: &String, _| text(s.clone()))
                .selection(Signal::new(Selection::new(mode)), |s: &String| s.clone())
                .row_height(ROW_H)
                .height(8.0 * ROW_H),
        )
    })
}

// ── A mutable one-column table ─────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct NameCol;

#[derive(Clone)]
struct Names {
    rows: Rc<RefCell<Vec<String>>>,
    columns: Rc<Vec<ColumnSpec<NameCol>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl Names {
    fn new(items: &[&str]) -> Self {
        Self {
            rows: Rc::new(RefCell::new(items.iter().map(|s| s.to_string()).collect())),
            columns: Rc::new(vec![ColumnSpec::new(
                NameCol,
                "Name".to_string(),
                ColumnWidth::Fixed(200.0),
            )]),
            notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        }
    }
    fn mutate(&self, f: impl FnOnce(&mut Vec<String>)) {
        f(&mut self.rows.borrow_mut());
        self.notifier.notify(&TableChange::Reset);
    }
}

impl TableModel for Names {
    type Item = String;
    type ColumnId = NameCol;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<NameCol>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: NameCol) -> Option<String> {
        self.rows.borrow().get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for Names {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

fn mount_table(model: &Names) -> HeadlessHarness<WidgetApp> {
    let model = model.clone();
    mount(move || {
        Box::new(
            // The selection is keyed by the row's name.
            table_view(model.clone())
                .selection(Signal::new(Selection::default()), |table_row| {
                    let m = table_row.model();
                    let row = table_row.index();
                    m.cell(row, NameCol).unwrap_or_default()
                })
                .cell_template(|_row, _col, name: &String| text(name.clone()))
                .row_height(ROW_H)
                .height(8.0 * ROW_H),
        )
    })
}

// ── The witnesses ──────────────────────────────────────────────────────────

#[test]
fn a_list_selection_follows_its_item_across_a_move_and_an_insert() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        let model = list_model(&["A", "B", "C", "D"]);
        let mut h = mount_list(&model, SelectionMode::Single);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "B";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let bounds = h
                .ax_hits()
                .into_iter()
                .find(|hit| {
                    matches!(hit.target, AxTarget::Widget(_))
                        && hit.node.name.as_deref() == Some(label)
                })
                .and_then(|hit| hit.bounds)
                .unwrap_or_else(|| {
                    panic!("a row content labelled {label:?} is published with bounds")
                });
            h.click_at(Point::new(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "control: clicking B selects {:?}",
                selected_labels(&h)
            ));
            return out;
        }
        model.move_item(1, 3);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "after moving B to the end the selection is {:?}, expected [\"B\"]",
                selected_labels(&h)
            ));
        }
        model.insert(0, "Z".to_string());
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "after inserting a row above B the selection is {:?}, expected [\"B\"]",
                selected_labels(&h)
            ));
        }
        out
    });
    assert!(
        findings.is_empty(),
        "a list selection does not follow its item:\n  {}",
        findings.join("\n  ")
    );
}

#[test]
fn deleting_the_selected_list_item_clears_the_selection_without_a_jump() {
    let selected = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let model = list_model(&["A", "B", "C", "D"]);
        let mut h = mount_list(&model, SelectionMode::Single);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "B";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let bounds = h
                .ax_hits()
                .into_iter()
                .find(|hit| {
                    matches!(hit.target, AxTarget::Widget(_))
                        && hit.node.name.as_deref() == Some(label)
                })
                .and_then(|hit| hit.bounds)
                .unwrap_or_else(|| {
                    panic!("a row content labelled {label:?} is published with bounds")
                });
            h.click_at(Point::new(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(selected_labels(&h), ["B"], "control: clicking B selects it");
        model.remove(1);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        selected_labels(&h)
    });
    assert!(
        selected.is_empty(),
        "deleting the selected item must leave nothing selected (no phantom, no \
         jump onto another row); selected: {selected:?}"
    );
}

#[test]
fn a_table_selection_follows_its_row_and_a_deleted_row_leaves_it() {
    let findings: Vec<String> = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut out = Vec::new();
        let model = Names::new(&["A", "B", "C", "D"]);
        let mut h = mount_table(&model);
        // w6-05b2-ii (F7): a table row item carries no name — its mounted
        // cells name it.
        let cell = h
            .ax_hits()
            .into_iter()
            .find(|hit| {
                matches!(hit.target, AxTarget::Widget(_)) && hit.node.name.as_deref() == Some("B")
            })
            .and_then(|hit| hit.bounds)
            .expect("a cell named \"B\" is published with bounds");
        h.click_at(Point::new(
            cell.origin.x + cell.size.width / 2.0,
            cell.origin.y + cell.size.height / 2.0,
        ));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "control: clicking B selects {:?}",
                selected_labels(&h)
            ));
            return out;
        }
        model.mutate(|rows| {
            let b = rows.remove(1);
            rows.push(b);
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "after moving row B to the end the selection is {:?}, expected [\"B\"]",
                selected_labels(&h)
            ));
        }
        model.mutate(|rows| rows.insert(0, "Z".to_string()));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if selected_labels(&h) != ["B"] {
            out.push(format!(
                "after inserting a row above B the selection is {:?}, expected [\"B\"]",
                selected_labels(&h)
            ));
        }
        model.mutate(|rows| rows.retain(|r| r != "B"));
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        if !selected_labels(&h).is_empty() {
            out.push(format!(
                "after deleting row B the selection is {:?}, expected nothing (no jump)",
                selected_labels(&h)
            ));
        }
        out
    });
    assert!(
        findings.is_empty(),
        "a table selection does not follow its row:\n  {}",
        findings.join("\n  ")
    );
}

#[test]
fn an_arrow_key_replaces_a_multiple_mode_selection() {
    let selected = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let model = list_model(&["A", "B", "C", "D"]);
        let mut h = mount_list(&model, SelectionMode::Multiple);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "A";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let label: &str = __w606_input_1;

            let bounds = h
                .ax_hits()
                .into_iter()
                .find(|hit| {
                    matches!(hit.target, AxTarget::Widget(_))
                        && hit.node.name.as_deref() == Some(label)
                })
                .and_then(|hit| hit.bounds)
                .unwrap_or_else(|| {
                    panic!("a row content labelled {label:?} is published with bounds")
                });
            h.click_at(Point::new(
                bounds.origin.x + bounds.size.width / 2.0,
                bounds.origin.y + bounds.size.height / 2.0,
            ));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(selected_labels(&h), ["A"], "control: clicking A selects it");
        h.press_key(Key::ArrowDown);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        selected_labels(&h)
    });
    assert_eq!(
        selected,
        ["B"],
        "an arrow key moves the selection (native lists): it must REPLACE the \
         selection with the next row, never toggle rows into it"
    );
}

/// **One public selection shape** (card `w5-24`): every collection view
/// binds a `Signal<Selection<K>>` keyed by the model — no position-keyed
/// `Option<usize>` / `Selection<usize>`, no path-shaped `Vec<..>` and no
/// index-addressed driver in the public surface.
#[test]
fn no_collection_view_exposes_a_position_keyed_or_path_shaped_selection() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut findings = Vec::new();
    for file in [
        "list_view.rs",
        "table_view.rs",
        "tree/widget.rs",
        "column_view.rs",
    ] {
        let text = std::fs::read_to_string(src.join(file)).expect("widget source");
        let lines: Vec<&str> = text.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim_start();
            if !trimmed.starts_with("pub fn ") {
                continue;
            }
            // The signature, up to its body.
            let mut sig = String::new();
            for l in &lines[i..] {
                sig.push_str(l.trim());
                sig.push(' ');
                if l.contains('{') || l.trim_end().ends_with(';') {
                    break;
                }
            }
            let compact: String = sig.split_whitespace().collect();
            let about_selection =
                compact.contains("selection") || compact.starts_with("pubfnselect");
            if !about_selection {
                continue;
            }
            let bad = [
                "Option<usize>",
                "Selection<usize>",
                "Signal<Vec<",
                "select_in_column",
                "selection_path_signal",
            ]
            .iter()
            .find(|needle| compact.contains(*needle));
            if let Some(needle) = bad {
                findings.push(format!("{file}:{}: `{needle}` in `{}`", i + 1, sig.trim()));
            } else if (compact.starts_with("pubfnselection(")
                || compact.starts_with("pubfnselection_signal("))
                && !compact.contains("Selection<")
            {
                findings.push(format!(
                    "{file}:{}: binds no `Selection<K>` in `{}`",
                    i + 1,
                    sig.trim()
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "a collection view exposes a selection that is not keyed by the model:\n  {}",
        findings.join("\n  ")
    );
}

/// **The retired drivers stay retired everywhere** (card `w5-24`, closing
/// arm): no source in the workspace defines or calls ColumnView's
/// index-addressed `select_in_column` or its stored-path
/// `selection_path_signal` — feature-gated worlds included, which the
/// default build never compiles (openapp-devtools under
/// `--features devtools,widget-body`).
#[test]
fn no_source_defines_or_calls_a_retired_selection_driver() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Split so this arm does not find its own needles.
    let needles = [
        concat!(".select_in", "_column("),
        concat!("fn select_in", "_column("),
        concat!(".selection_path", "_signal("),
        concat!("fn selection_path", "_signal("),
    ];
    let mut findings = Vec::new();
    let mut devtools_files = 0usize;
    let mut stack: Vec<std::path::PathBuf> = ["crates", "examples", "tests"]
        .iter()
        .map(|dir| root.join(dir))
        .collect();
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if path.file_name().is_some_and(|name| name != "target") {
                    stack.push(path);
                }
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            if path
                .components()
                .any(|c| c.as_os_str() == "openapp-devtools")
            {
                devtools_files += 1;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            for (i, code) in lexed.without_comments().lines().enumerate() {
                if let Some(needle) = needles.iter().find(|needle| code.contains(*needle)) {
                    findings.push(format!("{}:{}: `{needle}`", path.display(), i + 1));
                }
            }
        }
    }
    assert!(
        devtools_files > 0,
        "the scan must reach openapp-devtools (its feature world is never built by default)"
    );
    assert!(
        findings.is_empty(),
        "a retired ColumnView selection driver is back — select one node through \
         `.selection(Signal<Selection<NodeId>>)`, the path is derived:\n  {}",
        findings.join("\n  ")
    );
}

/// **One drop primitive** (card `w5-68`): every view that holds a shared
/// selection drops its vanished keys through `Selection::retain_present` —
/// the list and the table (through `row_keys::retain_live`), the tree and the
/// DevTools AX tree pane — and nothing
/// else removes keys by a predicate: `Selection` has no public `retain`, and
/// the retired widget-private `prune_vanished` is gone.
#[test]
fn one_drop_primitive_four_call_sites() {
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir");
    let read = |rel: &str| {
        std::fs::read_to_string(crates.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    };
    let mut findings = Vec::new();
    let selection = read("openapp-model/src/selection.rs");
    if selection.contains("pub fn retain(") {
        findings.push(
            "openapp-model/src/selection.rs: a public `Selection::retain` is back".to_string(),
        );
    }
    for site in [
        "openapp-widgets/src/tree/widget.rs",
        "openapp-devtools/src/inner/panes_widget/accessibility.rs",
    ] {
        let n = read(site).matches("Selection::retain_present(").count();
        if n != 1 {
            findings.push(format!(
                "{site}: {n} `Selection::retain_present` calls, want exactly 1"
            ));
        }
    }
    // The list and the table drop through ONE shared helper over their live
    // row keys, `row_keys::retain_live`, which hands `Selection::retain_present`
    // the rows' shared order (or a closure for a view without one).
    for site in [
        "openapp-widgets/src/list_view.rs",
        "openapp-widgets/src/table_view.rs",
    ] {
        let n = read(site).matches("row_keys::retain_live(").count();
        if n != 1 || read(site).contains("Selection::retain_present(") {
            findings.push(format!("{site}: {n} `row_keys::retain_live` calls, want exactly 1 and no direct `Selection::retain_present`"));
        }
    }
    if !read("openapp-widgets/src/row_keys.rs").contains("Selection::retain_present(") {
        findings.push("openapp-widgets/src/row_keys.rs: `retain_live` no longer drops through `Selection::retain_present`".to_string());
    }
    for dir in [
        "openapp-widgets/src",
        "openapp-widget/src",
        "openapp-devtools/src",
        "openapp-widgets-testkit/src",
    ] {
        let mut stack = vec![crates.join(dir)];
        while let Some(path) = stack.pop() {
            if path.is_dir() {
                for entry in std::fs::read_dir(&path).expect("read dir") {
                    stack.push(entry.expect("dir entry").path());
                }
            } else if path.extension().is_some_and(|e| e == "rs")
                && std::fs::read_to_string(&path)
                    .unwrap_or_default()
                    .contains("prune_vanished")
            {
                findings.push(format!(
                    "{}: the retired `prune_vanished` is back",
                    path.display()
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "one vanished-key drop, `Selection::retain_present`:\n  {}",
        findings.join("\n  ")
    );
}
