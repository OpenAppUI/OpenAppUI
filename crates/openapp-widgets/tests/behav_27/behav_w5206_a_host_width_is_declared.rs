//! **An item host alone in a hugging parent takes its DECLARED width** (card
//! `w5-206`; the source arms are conf_8 `conf_w5206_a_host_width_is_declared`;
//! the w3-12 sweep is behav_22).
//!
//! A hugging parent (a `column()` inside a `row()`, so the column sizes itself
//! to its content's max-content width) asks its child how wide it wants to be:
//! - a list answers its `item_width(..)`;
//! - a table answers its column policy — Fixed width, Auto at its measured width,
//!   Flex at the resize floor;
//! - a list with nothing declared is an honest FILL and answers 0. A debug
//!   diagnostic reports that once (`layout::fill_list_without_width`), and
//!   never for a declared list or a list whose parent gives it a width.
//!
//! The width is measured on the REAL mounted host: its committed box in the
//! runtime.
//!
//! # DO NOT delete / `#[ignore]` / weaken.
#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, spacer_of, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 640.0,
    height: 400.0,
};
const DECLARED: f32 = 137.0;
const EVENT: &str = "layout::fill_list_without_width";

/// A host under test: its constructor.
type Build = fn() -> Box<dyn Widget>;

/// `build` ALONE in a hugging parent: a column (hugs its content's width) in a
/// row, beside nothing it could borrow an extent from.
fn alone_in_a_hugging_parent(build: Build) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            openapp_widgets::row()
                .child(spacer_of(40.0))
                .child(column().child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    h
}

/// `build` as the window's root: its parent gives it the window's width.
fn given_a_width(build: Build) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    h
}

/// The committed box of the node whose short type name is `segment`.
fn box_of(
    h: &HeadlessHarness<WidgetApp>,
    segment: &str,
) -> Option<(
    WidgetId,
    openapp_geo::space::Rect<openapp_geo::space::Committed>,
)> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let bounds: std::collections::HashMap<_, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut stack = rt.live_geometry_roots_for_test();
    let mut visited = std::collections::HashSet::new();
    while let Some(id) = stack.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(w) = arena.get(id) else { continue };
        let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
        if short.split('<').next() == Some(segment) {
            if let Some(r) = bounds.get(&id) {
                return Some((id, *r));
            }
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    None
}

fn two_items() -> openapp_model::VecModel<String> {
    openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()])
}

/// A table model with the given columns and two rows.
#[derive(Clone)]
struct Columns {
    columns: Vec<openapp_model::ColumnSpec<u32>>,
    changes: openapp_model::Notifier<openapp_model::TableChange>,
}
impl Columns {
    fn new(widths: &[openapp_model::ColumnWidth]) -> Self {
        Self {
            columns: widths
                .iter()
                .enumerate()
                .map(|(i, w)| openapp_model::ColumnSpec::new(i as u32, String::new(), *w))
                .collect(),
            changes: openapp_model::Notifier::new(),
        }
    }
}
impl openapp_model::TableModel for Columns {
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
impl openapp_model::ModelPublisher for Columns {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.changes.clone()
    }
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=a VirtualList and a ListView declaring item_width(137), each mounted ALONE in a hugging parent (column in a row), commit exactly 137 wide; the same lists undeclared commit 0 wide (an honest fill)
#[test]
fn a_lists_width_alone_in_a_hugging_parent_is_its_declared_item_width() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        let cases: [(&str, Build, f32); 4] = [
            (
                "VirtualList",
                || {
                    Box::new(
                        openapp_widgets::virtual_list(two_items(), |s: &String, _| text(s.clone()))
                            .item_width(DECLARED),
                    )
                },
                DECLARED,
            ),
            (
                "ListView",
                || {
                    Box::new(
                        openapp_widgets::list_view(two_items(), |s: &String, _| text(s.clone()))
                            .item_width(DECLARED),
                    )
                },
                DECLARED,
            ),
            (
                "VirtualList",
                || {
                    Box::new(openapp_widgets::virtual_list(
                        two_items(),
                        |s: &String, _| text(s.clone()),
                    ))
                },
                0.0,
            ),
            (
                "ListView",
                || {
                    Box::new(openapp_widgets::list_view(two_items(), |s: &String, _| {
                        text(s.clone())
                    }))
                },
                0.0,
            ),
        ];
        for (name, build, want) in cases {
            let h = alone_in_a_hugging_parent(build);
            match box_of(&h, name) {
                None => failures.push(format!("{name}: never laid out")),
                Some((_, r)) if r.size.width != want => {
                    failures.push(format!(
                    "{name} (declared {}): alone in a hugging parent it is {} wide, want {want}",
                    if want > 0.0 { "item_width(137)" } else { "nothing" }, r.size.width))
                }
                Some(_) => {}
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-206] a list's width is not its declared item width:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=a TableView mounted ALONE in a hugging parent commits exactly its column policy's width — Fixed(80) + Flex(1) and Flex(3) each at the resize floor (24) — and a one-Flex table exactly the floor; no row is read (an Auto column measures its cells: behav_11's Auto-width witness)
#[test]
fn a_tables_width_alone_in_a_hugging_parent_is_its_column_policy() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        use openapp_model::ColumnWidth::{Fixed, Flex};
        let floor = 24.0;
        let mut failures = Vec::new();
        let cases: [(Build, f32, &str); 2] = [
            (
                || {
                    Box::new(
                        openapp_widgets::table_view(Columns::new(&[Fixed(80.0), Flex(1), Flex(3)]))
                            .cell_template(|_, _, s: &String| text(s.clone())),
                    )
                },
                80.0 + 2.0 * floor,
                "Fixed(80) + Flex(1) + Flex(3)",
            ),
            (
                || {
                    Box::new(
                        openapp_widgets::table_view(Columns::new(&[Flex(1)]))
                            .cell_template(|_, _, s: &String| text(s.clone())),
                    )
                },
                floor,
                "Flex(1)",
            ),
        ];
        for (build, want, policy) in cases {
            let h = alone_in_a_hugging_parent(build);
            match box_of(&h, "TableView") {
                None => failures.push(format!("{policy}: the table never laid out")),
                Some((_, r)) if r.size.width != want => failures.push(format!(
                    "{policy}: alone in a hugging parent the table is {} wide, want the policy's {want}", r.size.width)),
                Some(_) => {}
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-206] a table's width is not its column policy:\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L5; kind=behavioural; mechanism=the openapp_trace test subscriber over 3 frames each: an undeclared VirtualList / ListView left 0 wide by a hugging parent raises `layout::fill_list_without_width` exactly ONCE (not per frame); a declared list in the same parent and an undeclared list its parent gives a width raise none
#[test]
fn a_fill_list_left_zero_wide_is_reported_once() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut trace = openapp_trace::TestSubscriber::install();
        let mut failures = Vec::new();
        let count =
            |t: &openapp_trace::InstalledTestSubscriber| t.subscriber().find(EVENT, &[]).len();
        type Case = (
            &'static str,
            fn(Build) -> HeadlessHarness<WidgetApp>,
            Build,
            usize,
        );
        let cases: [Case; 6] = [
            (
                "undeclared VirtualList, hugging parent",
                alone_in_a_hugging_parent,
                || {
                    Box::new(openapp_widgets::virtual_list(
                        two_items(),
                        |s: &String, _| text(s.clone()),
                    ))
                },
                1,
            ),
            (
                "undeclared ListView, hugging parent",
                alone_in_a_hugging_parent,
                || {
                    Box::new(openapp_widgets::list_view(two_items(), |s: &String, _| {
                        text(s.clone())
                    }))
                },
                1,
            ),
            (
                "declared VirtualList, hugging parent",
                alone_in_a_hugging_parent,
                || {
                    Box::new(
                        openapp_widgets::virtual_list(two_items(), |s: &String, _| text(s.clone()))
                            .item_width(DECLARED),
                    )
                },
                0,
            ),
            (
                "declared ListView, hugging parent",
                alone_in_a_hugging_parent,
                || {
                    Box::new(
                        openapp_widgets::list_view(two_items(), |s: &String, _| text(s.clone()))
                            .item_width(DECLARED),
                    )
                },
                0,
            ),
            (
                "undeclared VirtualList, given a width",
                given_a_width,
                || {
                    Box::new(openapp_widgets::virtual_list(
                        two_items(),
                        |s: &String, _| text(s.clone()),
                    ))
                },
                0,
            ),
            (
                "undeclared ListView, given a width",
                given_a_width,
                || {
                    Box::new(openapp_widgets::list_view(two_items(), |s: &String, _| {
                        text(s.clone())
                    }))
                },
                0,
            ),
        ];
        for (name, mount, build, want) in cases {
            trace.subscriber_mut().drain();
            let mut h = mount(build);
            for _ in 0..3 {
                let _ = h.tick();
            }
            let got = count(&trace);
            if got != want {
                failures.push(format!(
                    "{name}: `{EVENT}` raised {got} time(s) over 6 frames, want {want}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-206] the fill-list diagnostic:\n{}",
            failures.join("\n")
        );
    });
}
