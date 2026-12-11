//! A chart and a sheet take the shared accessibility builders.
//!
//! `Chart` / `TypedChart` and `SheetView` publish nodes of their own (the
//! chart's group, named by its title or a catalog summary; the sheet's grid).
//! The shared `Accessible` builders fold onto those nodes: a declared name
//! wins over the title or summary and names the sheet's grid, and
//! `accessibility_hidden()` publishes nothing.
//!
//! The builders are applied through a probe that compiles whether or not the
//! type implements `Accessible` (method resolution takes the declaring arm
//! when the type has it, else the plain arm), so a missing implementation
//! fails on the published tree, not on the build.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::Size;
use openapp_model::SparseGridModel;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::build_arena::Child;
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::{line_chart, sheet_view};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 320.0,
};

/// What the probe declares on a widget.
#[derive(Clone, Copy)]
enum Declare {
    Label(&'static str),
    Hidden,
}

/// A widget waiting for its declaration.
struct Probe<W>(Cell<Option<W>>, Declare);

/// The declaring arm, taken when the widget implements `Accessible`.
trait ViaAccessible {
    fn root(&self) -> (Child, bool);
}
impl<W: Accessible + Widget + 'static> ViaAccessible for Probe<W> {
    fn root(&self) -> (Child, bool) {
        let widget = self.0.take().expect("declared once");
        let widget = match self.1 {
            Declare::Label(name) => widget.accessibility_label(name),
            Declare::Hidden => widget.accessibility_hidden(),
        };
        (WidgetApp::root(widget), true)
    }
}

/// The plain arm: the widget takes no declaration.
// The fallback arm is dead code once every probed type has the declaring
// arm; it is what keeps the witness compiling (and RED) when one does not.
#[allow(dead_code)]
trait Plain {
    fn root(&self) -> (Child, bool);
}
impl<W: Widget + 'static> Plain for &Probe<W> {
    fn root(&self) -> (Child, bool) {
        (
            WidgetApp::root(self.0.take().expect("declared once")),
            false,
        )
    }
}

/// `$widget` (a concrete type) with `$declare` applied when it can take it.
macro_rules! declared {
    ($widget:expr, $declare:expr) => {{
        #[allow(unused_imports)]
        use {Plain as _, ViaAccessible as _};
        let probe = Probe(Cell::new(Some($widget)), $declare);
        (&probe).root()
    }};
}

/// Mount the root `build` returns; `applied` records whether the declaration
/// reached the widget.
fn mount(
    build: impl FnOnce() -> (Child, bool) + 'static,
    applied: Rc<Cell<bool>>,
) -> HeadlessHarness<WidgetApp> {
    let app = WidgetApp::new_once(move || {
        let (root, declared) = build();
        applied.set(declared);
        root
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let _ = h.advance(Duration::from_millis(16));
    h
}

fn published(h: &HeadlessHarness<WidgetApp>) -> Vec<(accesskit::NodeId, accesskit::Node)> {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
        .nodes
}

fn roles_named(nodes: &[(accesskit::NodeId, accesskit::Node)], name: &str) -> Vec<accesskit::Role> {
    nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(name))
        .map(|(_, n)| n.role())
        .collect()
}

fn revenue() -> Vec<f64> {
    vec![3.0, 5.0, 4.0, 6.0]
}

/// A declared name wins over the chart's title and names the chart's node.
#[test]
fn a_declared_label_names_the_chart_node() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let applied = Rc::new(Cell::new(false));
        let h = mount(
            || {
                declared!(
                    line_chart(revenue()).title("Sales"),
                    Declare::Label("Revenue")
                )
            },
            applied.clone(),
        );
        let nodes = published(&h);
        assert!(
            applied.get(),
            "a chart takes no `accessibility_label(..)`: TypedChart does not implement \
             the shared `Accessible` builders"
        );
        assert_eq!(
            roles_named(&nodes, "Revenue"),
            vec![accesskit::Role::Group],
            "the chart's group is named by the declared label"
        );
        assert!(
            roles_named(&nodes, "Sales").is_empty(),
            "the declared label replaces the title as the chart's name"
        );
    });
}

/// `accessibility_hidden()` takes the chart, its items and its data table out
/// of the tree.
#[test]
fn a_hidden_chart_publishes_nothing() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let applied = Rc::new(Cell::new(false));
        let h = mount(
            || declared!(line_chart(revenue()).title("Sales"), Declare::Hidden),
            applied.clone(),
        );
        let nodes = published(&h);
        assert!(
            applied.get(),
            "a chart takes no `accessibility_hidden()`: TypedChart does not implement \
             the shared `Accessible` builders"
        );
        assert!(
            roles_named(&nodes, "Sales").is_empty(),
            "a hidden chart publishes no node; got {:?}",
            roles_named(&nodes, "Sales")
        );
    });
}

/// A declared name names the sheet's grid.
#[test]
fn a_declared_label_names_the_sheet_grid() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let applied = Rc::new(Cell::new(false));
        let h = mount(
            || declared!(sheet_view(SparseGridModel::new()), Declare::Label("Budget")),
            applied.clone(),
        );
        let nodes = published(&h);
        assert!(
            applied.get(),
            "a sheet takes no `accessibility_label(..)`: SheetView does not implement \
             the shared `Accessible` builders"
        );
        assert_eq!(
            roles_named(&nodes, "Budget"),
            vec![accesskit::Role::Grid],
            "the declared label names the sheet's grid (and only the grid)"
        );
    });
}

/// `accessibility_hidden()` takes the sheet's grid out of the tree.
#[test]
fn a_hidden_sheet_publishes_no_grid() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let applied = Rc::new(Cell::new(false));
        let h = mount(
            || declared!(sheet_view(SparseGridModel::new()), Declare::Hidden),
            applied.clone(),
        );
        let nodes = published(&h);
        assert!(
            applied.get(),
            "a sheet takes no `accessibility_hidden()`: SheetView does not implement \
             the shared `Accessible` builders"
        );
        assert!(
            nodes.iter().all(|(_, n)| n.role() != accesskit::Role::Grid),
            "a hidden sheet publishes no grid"
        );
    });
}
