//! Shared build recipes with measured geometry/lifecycle contracts beside them.
use openapp_geo::Size;
use openapp_platform::{
    headless::HeadlessHarness,
    query::{By, Query, Scope},
};
use openapp_signals::Signal;
use openapp_widget::{Accessible, Sizable, Visibility, Widget, WidgetApp};
use openapp_widgets::{button, column, container, row, tab_panel, Splitter};
/// Independent declared relationships; dimensions come from the build recipe.
#[derive(Clone, Debug)]
pub enum Expectation {
    Size(&'static str, f32, f32),
    Rect(&'static str, f32, f32, f32, f32),
    HorizontalGap(&'static str, &'static str, f32),
    SpansWindow(&'static str, &'static str),
    VerticalGap(&'static str, &'static str, f32),
    EqualWidths(&'static str, &'static str),
    LeftOf(&'static str, &'static str),
    Disabled(&'static str),
    HiddenMounted(&'static str),
    InsideWindow(&'static str),
}
/// A build recipe must run inside the real build scope, before measurement.
pub struct Fixture {
    pub name: &'static str,
    pub viewport: Size,
    pub expectations: Vec<Expectation>,
    build: Box<dyn FnOnce() -> Box<dyn Widget>>,
}
impl Fixture {
    /// Build the recipe inside an App build session (no mount, tick or warmup).
    pub fn build_root(self) -> Box<dyn Widget> {
        (self.build)()
    }
    /// Mount through the shared settled installer.
    pub fn mount(self) -> (HeadlessHarness<WidgetApp>, Vec<Expectation>) {
        (crate::mount(self.viewport, self.build), self.expectations)
    }
}
fn fixture(
    name: &'static str,
    viewport: Size,
    expectations: Vec<Expectation>,
    build: impl FnOnce() -> Box<dyn Widget> + 'static,
) -> Fixture {
    Fixture {
        name,
        viewport,
        expectations,
        build: Box::new(build),
    }
}
fn leaf(label: &'static str) -> impl Widget {
    button(label).width(40.0).height(24.0)
}
/// Hugging column: two declared 40×24 children, separated by an 8-point gap.
pub fn hugging_column() -> Fixture {
    fixture(
        "hugging_column",
        Size {
            width: 208.0,
            height: 160.0,
        },
        vec![
            Expectation::Size("Hugging column", 40.0, 56.0),
            Expectation::Size("A", 40.0, 24.0),
            Expectation::Size("B", 40.0, 24.0),
            Expectation::VerticalGap("A", "B", 8.0),
        ],
        || {
            Box::new(
                container().body(
                    column()
                        .hug()
                        .hug_cross()
                        .accessibility_label("Hugging column")
                        .gap(8.0)
                        .child(leaf("A"))
                        .child(leaf("B")),
                ),
            )
        },
    )
}
/// Filled row: two equal Fill tracks separated by 8 points.
pub fn filled_row() -> Fixture {
    fixture(
        "filled_row",
        Size {
            width: 208.0,
            height: 160.0,
        },
        vec![
            Expectation::EqualWidths("A", "B"),
            Expectation::HorizontalGap("A", "B", 8.0),
            Expectation::SpansWindow("A", "B"),
        ],
        || {
            Box::new(
                row()
                    .gap(8.0)
                    .width(openapp_widget::Dimension::Percent(1.0))
                    .child(button("Cell").accessibility_label("A").fill().height(24.0))
                    .child(button("Cell").accessibility_label("B").fill().height(24.0)),
            )
        },
    )
}
/// Three panes preserving the old nested split’s 1:1:2 geometry.
pub fn nested_split() -> Fixture {
    fixture(
        "nested_split",
        Size {
            width: 640.0,
            height: 240.0,
        },
        vec![
            Expectation::Rect("A", 0.0, 0.0, 160.0, 240.0),
            Expectation::Rect("B", 160.0, 0.0, 160.0, 240.0),
            Expectation::Rect("C", 320.0, 0.0, 320.0, 240.0),
        ],
        || {
            Box::new(
                Splitter::new(vec![leaf("A"), leaf("B"), leaf("C")])
                    .sizes(Signal::new(vec![1.0, 1.0, 2.0]))
                    .mins(vec![0.0; 3]),
            )
        },
    )
}
/// A genuinely modal-rooted dialog, not an isolated paint component.
pub fn modal_dialog() -> Fixture {
    fixture(
        "modal_dialog",
        Size {
            width: 400.0,
            height: 280.0,
        },
        vec![
            Expectation::Size("Dialog body", 80.0, 24.0),
            Expectation::InsideWindow("Dialog body"),
        ],
        || {
            Box::new(
                openapp_widgets::modal_dialog(
                    Signal::new(true),
                    container().width(96.0).height(64.0).body(
                        button("Body")
                            .accessibility_label("Dialog body")
                            .width(80.0)
                            .height(24.0),
                    ),
                )
                .title("Dialog"),
            )
        },
    )
}
/// Plain content receives Disabled from a real ancestor.
pub fn disabled_subtree() -> Fixture {
    fixture(
        "disabled_subtree",
        Size {
            width: 208.0,
            height: 160.0,
        },
        vec![
            Expectation::Disabled("A"),
            Expectation::Size("A", 40.0, 24.0),
        ],
        || Box::new(container().disabled(true).body(leaf("A"))),
    )
}
/// One shown body and one retained hidden body.
pub fn hidden_tab_bodies() -> Fixture {
    fixture(
        "hidden_tab_bodies",
        Size {
            width: 320.0,
            height: 240.0,
        },
        vec![
            Expectation::HiddenMounted("Hidden body"),
            Expectation::InsideWindow("Shown body"),
        ],
        || {
            Box::new(
                tab_panel(Signal::new(0u8))
                    .tab(0, "First", button("Shown body").width(140.0).height(24.0))
                    .tab(1, "Second", button("Hidden body").width(140.0).height(24.0)),
            )
        },
    )
}
/// Nested tabs preserve a hidden grandchild under an inactive outer body.
pub fn nested_tab_chain() -> Fixture {
    fixture(
        "nested_tab_chain",
        Size {
            width: 400.0,
            height: 320.0,
        },
        vec![
            Expectation::HiddenMounted("Hidden grandchild"),
            Expectation::InsideWindow("Shown body"),
        ],
        || {
            Box::new(
                tab_panel(Signal::new(0u8))
                    .tab(0, "First", button("Shown body").width(140.0).height(24.0))
                    .tab(
                        1,
                        "Second",
                        tab_panel(Signal::new(0u8)).tab(
                            0,
                            "Inner",
                            button("Hidden grandchild").width(140.0).height(24.0),
                        ),
                    ),
            )
        },
    )
}
/// Assert every declared relationship against current publication and arena visibility.
pub fn measure(h: &HeadlessHarness<WidgetApp>, expectations: &[Expectation]) -> Result<(), String> {
    let runtime = h
        .app()
        .runtime(h.window_id())
        .ok_or("receiving runtime absent")?;
    let hit = |label: &str| {
        h.find(Query::label(label))
            .unique_ax()
            .ok_or_else(|| format!("{label}: missing published target"))
    };
    let rect = |label: &str| {
        let id = hit(label)?
            .widget_id()
            .ok_or("target has no widget owner")?;
        h.widget_bounds(id)
            .ok_or_else(|| format!("{label}: no committed bounds"))
    };
    for expected in expectations {
        let close = |a: f32, b: f32| (a - b).abs() < 0.001;
        let pass = match expected {
            Expectation::Rect(name, x, y, w, h) => {
                let r = rect(name)?;
                close(r.origin.x, *x)
                    && close(r.origin.y, *y)
                    && close(r.size.width, *w)
                    && close(r.size.height, *h)
            }
            Expectation::HorizontalGap(a, b, gap) => {
                let a = rect(a)?;
                let b = rect(b)?;
                close(b.origin.x - a.origin.x - a.size.width, *gap)
            }
            Expectation::SpansWindow(a, b) => {
                let a = rect(a)?;
                let b = rect(b)?;
                close(a.origin.x, 0.0) && close(b.origin.x + b.size.width, h.size().width)
            }
            Expectation::Size(name, w, h) => {
                let r = rect(name)?;
                close(r.size.width, *w) && close(r.size.height, *h)
            }
            Expectation::VerticalGap(a, b, gap) => {
                let a = rect(a)?;
                let b = rect(b)?;
                close(b.origin.y - a.origin.y - a.size.height, *gap)
            }
            Expectation::EqualWidths(a, b) => {
                let a = rect(a)?;
                let b = rect(b)?;
                a.size.width > 0.0 && close(a.size.width, b.size.width)
            }
            Expectation::LeftOf(a, b) => {
                let a = rect(a)?;
                let b = rect(b)?;
                a.origin.x + a.size.width <= b.origin.x + 0.001
            }
            Expectation::Disabled(name) => hit(name)?.node.state.disabled,
            Expectation::HiddenMounted(name) => {
                if !h.find(Query::label(name)).into_ax().is_empty() {
                    return Err(format!("{name}: hidden target is shown"));
                }
                // Name on the actual widget, since hidden bodies have no AX publication.
                let nodes = runtime.find(Query {
                    by: By::TypeName("Button"),
                    scope: Scope::Mounted,
                    root: None,
                    name: None,
                });
                nodes.iter().any(|id| {
                    runtime.arena().visibility(*id) == Visibility::HiddenSubtree
                        && runtime.arena().get(*id).is_some_and(|widget| {
                            widget
                                .accessibility()
                                .is_some_and(|node| node.name.as_deref() == Some(*name))
                        })
                })
            }
            Expectation::InsideWindow(name) => {
                let r = rect(name)?;
                let s = h.size();
                r.size.width > 0.0
                    && r.size.height > 0.0
                    && r.origin.x >= 0.0
                    && r.origin.y >= 0.0
                    && r.origin.x + r.size.width <= s.width + 0.001
                    && r.origin.y + r.size.height <= s.height + 0.001
            }
        };
        if !pass {
            return Err(format!("measured expectation failed: {expected:?}"));
        }
    }
    Ok(())
}
