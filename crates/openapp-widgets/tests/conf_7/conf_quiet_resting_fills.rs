//! **Every stock quiet resting fill clears the quiet bar against the ground it
//! sits on** (card `w3-03`, the owner's sheet-3 pick).
//!
//! THE CRITERION — a fill joins this roster by it, not by a list: a RESTING
//! fill (worn with no pointer, focus or press state driving it) whose ONLY
//! separation from the page is the fill itself — no border, no ink, no shape
//! of its own marks it. Such a fill must read as a shape: ≥ 1.15:1 against the
//! ground under it, in every stock theme, on both grounds a resting fill sits
//! on (the page `background` and a `surface` panel). Today that is the
//! Breadcrumb segment chip (`defaults::quiet_fill`) and the unfocused selected
//! row (`Theme::derived_selection_inactive`) of every collection that wears
//! it. A neutral CONTROL fill (`defaults::neutral_fill`: Secondary button,
//! chip, track, stepper) is out of scope: its border, ink and shape separate
//! it.
//!
//! Measured on RENDERED pixels through the real runtime. Each case mounts
//! twice on the same ground, once wearing the fill and once not (the
//! collections: nothing selected; the Breadcrumb: an empty path). The fill is
//! the dominant colour among the pixels that differ; the ground is the
//! dominant colour of the same pixels in the plain mount.
//!
//! The bar is the owner's number, written here as a LITERAL: lowering
//! `contrast::QUIET_FILL_TARGET` turns the light Breadcrumb cells RED.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::HashMap;

use openapp_geo::{Alignment, Size};
use openapp_model::{MapTreeModel, Selection, SelectionMode, VecModel};
use openapp_paint::{Color, Paint};
use openapp_signals::Signal;

use openapp_style::Theme;
use openapp_widget::{Sizable as _, Styled as _, Widget, WidgetApp};
use openapp_widgets::{column, container, row, spacer_of, text};

use crate::common::on_main;
use crate::style_support::roster::{sweep_table, sweep_tree};

/// The owner's quiet bar (sheet 3) — a literal, NOT the production constant.
const OWNER_QUIET_BAR: f64 = 1.15;

pub(crate) const WIN: Size = Size {
    width: 480.0,
    height: 200.0,
};
pub(crate) const PAD: f32 = 16.0;

/// A stock theme's constructor.
pub(crate) type ThemeCtor = fn() -> Theme;

pub(crate) const STOCK: &[(&str, ThemeCtor)] = &[
    ("light", Theme::light),
    ("dark", Theme::dark),
    ("devtools_graphite", Theme::devtools_graphite),
    ("system", Theme::system),
];

/// A roster case: its name, the resting fill it wears, and how to build it
/// wearing that fill (`true`) or not (`false`).
pub(crate) struct Case {
    pub(crate) name: &'static str,
    pub(crate) fill: &'static str,
    pub(crate) build: fn(bool) -> Box<dyn Widget>,
}

fn breadcrumb(wearing: bool) -> Box<dyn Widget> {
    let path = if wearing {
        vec!["Home".to_string(), "Docs".to_string(), "Guide".to_string()]
    } else {
        Vec::new()
    };
    Box::new(openapp_widgets::breadcrumb(
        Signal::new(path),
        |s: &String| s.clone(),
    ))
}

fn list(wearing: bool) -> Box<dyn Widget> {
    let mut s = Selection::new(SelectionMode::Single);
    if wearing {
        s.click("Drafts".to_string());
    }
    Box::new(
        openapp_widgets::list_view(
            VecModel::from(vec![
                "Inbox".to_string(),
                "Drafts".to_string(),
                "Sent".to_string(),
            ]),
            |s: &String, _| text(s.clone()),
        )
        .selection(Signal::new(s), |s: &String| s.clone())
        .height(96.0),
    )
}

fn tree(wearing: bool) -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::Tree::new(sweep_tree(), openapp_widgets::TreeCell::display)
            .selection(Signal::new(if wearing {
                Selection::single(0u32)
            } else {
                Selection::default()
            }))
            .height(96.0),
    )
}

fn columns(wearing: bool) -> Box<dyn Widget> {
    let mut t = MapTreeModel::<u64, String>::new(0, "root".into());
    t.insert_child(0, 10, "Apples".into()).unwrap();
    t.insert_child(0, 11, "Bananas".into()).unwrap();
    t.insert_child(10, 100, "Fuji".into()).unwrap();
    // A LEAF is selected, so no further column opens: the only change is
    // the row's fill.
    let selected = if wearing {
        Selection::single(11u64)
    } else {
        Selection::default()
    };
    Box::new(
        openapp_widgets::column_view(t, openapp_widgets::TreeCell::display)
            .selection(Signal::new(selected))
            .height(110.0),
    )
}

fn table(wearing: bool) -> Box<dyn Widget> {
    Box::new(
        openapp_widgets::table_view(sweep_table())
            .selection(
                Signal::new(if wearing {
                    Selection::single(1usize)
                } else {
                    Selection::default()
                }),
                |table_row| table_row.index(),
            )
            .height(110.0),
    )
}

fn selectable_rows(wearing: bool) -> Box<dyn Widget> {
    // Definite heights: SelectableRow has no content floor of its own, so a
    // hug column would stack the rows onto each other.
    let r = |label: &'static str, selected: bool| {
        openapp_widgets::selectable_row(text(label))
            .selected(Signal::new(selected))
            .height(24.0)
    };
    Box::new(
        column()
            .child(r("Inbox", false))
            .child(r("Drafts", wearing))
            .child(r("Sent", false)),
    )
}

pub(crate) fn cases() -> Vec<Case> {
    const INACTIVE: &str = "Theme::derived_selection_inactive";
    vec![
        Case {
            name: "Breadcrumb segment chip",
            fill: "defaults::quiet_fill",
            build: breadcrumb,
        },
        Case {
            name: "ListView unfocused selected row",
            fill: INACTIVE,
            build: list,
        },
        Case {
            name: "Tree unfocused selected row",
            fill: INACTIVE,
            build: tree,
        },
        Case {
            name: "ColumnView unfocused selected row",
            fill: INACTIVE,
            build: columns,
        },
        Case {
            name: "TableView unfocused selected row",
            fill: INACTIVE,
            build: table,
        },
        Case {
            name: "SelectableRow selected",
            fill: INACTIVE,
            build: selectable_rows,
        },
    ]
}

/// The window's pixels with `build(wearing)` mounted on a `ground` panel.
fn pixels(
    theme: &Theme,
    ground: Color,
    build: fn(bool) -> Box<dyn Widget>,
    wearing: bool,
) -> Vec<u8> {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            container()
                .width(WIN.width)
                .height(WIN.height)
                .background(Paint::Solid(ground))
                .align(Alignment::TopLeft)
                .body(
                    column().child(spacer_of(PAD)).child(
                        row()
                            .child(spacer_of(PAD))
                            .child(container().width(420.0).body(build(wearing))),
                    ),
                ),
        )
    })
    .theme(Signal::new(theme.clone()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 6;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.framebuffer_rgba()
}

fn dominant(counts: HashMap<[u8; 4], usize>) -> Option<Color> {
    counts
        .into_iter()
        .max_by_key(|(px, n)| (*n, *px))
        .map(|(px, _)| Color::rgba(px[0], px[1], px[2], px[3]))
}

/// `(fill, ground, changed pixel count)` measured for one case.
fn measure(theme: &Theme, ground: Color, case: &Case) -> Option<(Color, Color, usize)> {
    let with = pixels(theme, ground, case.build, true);
    let without = pixels(theme, ground, case.build, false);
    assert_eq!(
        with.len(),
        without.len(),
        "{}: the two mounts differ in size",
        case.name
    );
    let mut fill = HashMap::new();
    let mut under = HashMap::new();
    let mut changed = 0;
    for (a, b) in with.chunks_exact(4).zip(without.chunks_exact(4)) {
        if a != b {
            changed += 1;
            *fill.entry([a[0], a[1], a[2], a[3]]).or_insert(0) += 1;
            *under.entry([b[0], b[1], b[2], b[3]]).or_insert(0) += 1;
        }
    }
    Some((dominant(fill)?, dominant(under)?, changed))
}

pub(crate) fn hex(c: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

#[test]
fn every_stock_quiet_resting_fill_clears_the_quiet_bar_on_its_ground() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        for (theme_name, ctor) in STOCK {
            let theme = ctor();
            for (ground_name, ground) in
                [("background", theme.background), ("surface", theme.surface)]
            {
                for case in cases() {
                    match measure(&theme, ground, &case) {
                        // A fill that paints nothing measurable is itself a
                        // failure: the arm must never pass vacuously.
                        None => failures.push(format!(
                            "Theme::{theme_name}() on {ground_name}: {} ({}) painted no fill",
                            case.name, case.fill
                        )),
                        Some((fill, under, changed)) => {
                            let ratio = (fill).contrast_against(under);
                            if ratio < OWNER_QUIET_BAR {
                                failures.push(format!(
                                    "Theme::{theme_name}() on {ground_name}: {} ({}) {} on {} = \
                                     {ratio:.3}:1 < {OWNER_QUIET_BAR}:1 ({changed} px changed)",
                                    case.name,
                                    case.fill,
                                    hex(fill),
                                    hex(under)
                                ));
                            }
                        }
                    }
                }
            }
        }
        assert!(
            failures.is_empty(),
            "a stock quiet resting fill reads as no shape on its ground:\n  {}",
            failures.join("\n  ")
        );
    });
}

/// The theme list above is complete: every `pub fn <name>() -> Self` in an
/// `impl Theme` block of `theme.rs` is in [`STOCK`].
#[test]
fn every_stock_theme_is_measured() {
    let src = include_str!("../../../openapp-style/src/theme.rs");
    let mut found = Vec::new();
    for block in src.split("\nimpl Theme {").skip(1) {
        let body = block.split("\nimpl ").next().unwrap_or(block);
        for line in body.lines() {
            if let Some(rest) = line.trim().strip_prefix("pub fn ") {
                if let Some((name, sig)) = rest.split_once('(') {
                    if sig.starts_with(") -> Self") || sig.starts_with(") -> Theme") {
                        found.push(name.to_string());
                    }
                }
            }
        }
    }
    assert!(
        !found.is_empty(),
        "the scan found no Theme constructor: the parser rotted"
    );
    let missing: Vec<_> = found
        .iter()
        .filter(|n| !STOCK.iter().any(|(s, _)| s == n))
        .collect();
    assert!(
        missing.is_empty(),
        "stock Theme constructors the quiet-fill arm skips: {missing:?}"
    );
}
