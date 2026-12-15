//! **The STYLEABLE ROSTER — one mountable instance per widget that carries the
//! one style storage (shared, not a test module).**
//!
//! Card `style-one-storage`: every widget that `impl Styleable` also has the
//! whole property vocabulary (the blanket `Styled`), so the sweeps that have to
//! cover "every styleable widget" — does an accepted target actually reach the
//! pixels, does a paint-only write ever re-measure — walk THIS list. A widget
//! is added here by its own constructor, so nothing is exempt by omission: the
//! completeness arm in `behav_style_target_soundness` reconciles the roster
//! against the `impl Styleable` lines in the crate's source.
//!
//! Construction is SESSION-ONLY (phase 7.3): every `build` runs INSIDE a build
//! scope, never before it.

#![allow(dead_code)]

use openapp_geo::Insets;
use openapp_paint::{Color, Paint, Shadow};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::{Border, BorderStyle, Outline, Style, StyleTarget, Styleable};
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Sizable, Styled, Widget};
use openapp_widgets::{
    badge, button, checkbox, chip::chip, code_area, color_well, column, combobox, container,
    date_picker, dropdown, font_picker, group_box, icon, image, lcd_display, menu_button,
    number_field, radio_group, rich_doc_area, rich_text_area, rich_text_field, row,
    segmented_control, split_button, switch, text, text_area, text_field, time_picker,
    toggle_button, toolbar,
};

/// The sentinel every declaration in this roster carries — a colour no theme
/// or palette uses, so a pixel carrying it can only come from the declaration.
pub const SENTINEL: Color = Color::rgb(0xF2, 0x0B, 0xA7);

/// What a case declares on its widget.
pub enum Decl {
    /// Nothing — the plain widget (the comparison baseline).
    Plain,
    /// One box target, with the sentinel.
    Box(StyleTarget),
    /// A fill PLUS one box target — the comparison pair for a target that only
    /// changes GEOMETRY (a padding, a radius): against the fill alone, the
    /// difference is the target's.
    FilledBox(StyleTarget),
    /// A fill with a declared SQUARE corner radius — the radius baseline.
    ///
    /// A radius is clamped to half the box's shorter side
    /// (`Rect::normalized_corner_radius`), and a pill-shaped widget's STOCK
    /// radius already IS that half. A larger declared radius therefore clamps
    /// back onto the stock pill and moves no pixel, even though the widget
    /// honours the declaration perfectly — so "declared vs undeclared" cannot
    /// answer the question for a pill. TWO DECLARED radii can: if the declared
    /// value reaches the paint at all, a square and a pill differ.
    SquaredBox,
    /// A PAINT-ONLY field bound to a signal (`color`).
    PaintSignal(Signal<Color>),
    /// A LAYOUT-AFFECTING field bound to a signal (`font_size`).
    LayoutSignal(Signal<f32>),
}

/// Apply `decl` through the public builders. A box target the widget does not
/// paint PANICS here (the rejection rule) — a caller that sweeps targets
/// catches it.
pub fn apply<W: Styleable>(w: W, decl: &Decl) -> W {
    match decl {
        Decl::Plain => w,
        Decl::Box(StyleTarget::Background) => w.background(Paint::Solid(SENTINEL)),
        Decl::Box(StyleTarget::Padding) => w.padding(Insets::uniform(21.0)),
        Decl::Box(StyleTarget::Border) => w.border(Border::new(6.0, BorderStyle::Solid, SENTINEL)),
        // A radius is only visible on a filled box, so the fill rides along:
        // the comparison baseline for this target declares the fill alone.
        // (A widget that rejects the fill — ColorWell's swatch, whose fill is
        // the bound colour — shows the radius on its own box.)
        Decl::Box(StyleTarget::CornerRadius) => {
            let mut style = Style::default().with_corner_radius(19.0);
            style.background = w.supports(StyleTarget::Background).then(|| SENTINEL.into());
            w.style(style)
        }
        Decl::Box(StyleTarget::Shadow) => {
            w.shadow(Shadow::new(openapp_geo::Point::new(0.0, 7.0), 0.0, SENTINEL).with_spread(5.0))
        }
        Decl::Box(StyleTarget::Outline) => w.outline(Outline::new(5.0, 3.0, SENTINEL)),
        Decl::SquaredBox => w.style(
            Style::default()
                .with_background(SENTINEL)
                .with_corner_radius(0.0),
        ),
        Decl::Box(_) => w,
        Decl::FilledBox(target) => apply(w.background(Paint::Solid(SENTINEL)), &Decl::Box(*target)),
        Decl::PaintSignal(sig) => w.color(sig.clone()),
        Decl::LayoutSignal(sig) => w.font_size(sig.clone()),
    }
}

/// A target that changes only GEOMETRY — it needs a fill under it to show.
pub fn needs_a_fill(target: StyleTarget) -> bool {
    matches!(target, StyleTarget::Padding | StyleTarget::CornerRadius)
}

/// The declaration pair a target is judged by: the fill alone versus the fill
/// plus the target for a geometry-only one, else the plain widget versus the
/// target. A widget that rejects the fill is judged on the plain pair.
pub fn comparison(target: StyleTarget, supports_fill: bool) -> (Decl, Decl) {
    match target {
        // The radius is judged against a DECLARED square, not against the
        // stock look — see [`Decl::SquaredBox`].
        StyleTarget::CornerRadius if supports_fill => (Decl::SquaredBox, Decl::FilledBox(target)),
        t if needs_a_fill(t) && supports_fill => {
            (Decl::Box(StyleTarget::Background), Decl::FilledBox(t))
        }
        t => (Decl::Plain, Decl::Box(t)),
    }
}

/// The explicitly identified surface controlled by the shared style axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimaryGeometry {
    SliderThumb,
    RangeThumbs,
    DialIndicator,
}

pub struct Case {
    /// The implementing type's name, as `impl Styleable for …` spells it.
    pub name: &'static str,
    /// Range controls declare their primary geometry and wash ground explicitly.
    pub primary: Option<(PrimaryGeometry, openapp_style::GroundRole)>,
    /// Does the widget report that it honours `target`?
    pub supports: fn(StyleTarget) -> bool,
    /// A populated instance carrying `decl`.
    pub build: fn(&Decl) -> Box<dyn Widget>,
}

fn menu_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![MenuItem::item(
            "New",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.styleable_fixtures.rs:145",
            openapp_signals::Event::new(),
        )],
    )
}

fn model() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::from("hello".to_string()))
}

fn styled_model() -> StyledString {
    StyledString::with_text("hello", RichStyle::default())
}

fn calendar_date() -> openapp_widgets::CalendarDate {
    openapp_widgets::CalendarDate::from_ymd(2026, 9, 20)
}

fn date_time() -> openapp_widgets::DateTime {
    openapp_widgets::DateTime::new(calendar_date(), openapp_widgets::Time::from_hms(10, 30, 0))
}

fn glyph() -> openapp_paint::Icon {
    openapp_paint::Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" fill="currentColor"/></svg>"##,
    )
    .expect("parse glyph")
}

/// One case per `impl Styleable` in openapp-widgets.
/// A two-tab panel (styleable-adoption family 4).
pub fn roster_tabs() -> openapp_widgets::TabPanel<u8> {
    openapp_widgets::tab_panel(Signal::new(0u8))
        .tab(0u8, "A", text("a"))
        .tab(1u8, "B", text("b"))
}

/// A two-segment breadcrumb.
pub fn roster_crumbs() -> openapp_widgets::Breadcrumb<String> {
    openapp_widgets::breadcrumb(
        Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
        |s: &String| s.clone(),
    )
}

/// Three string rows `r0`..`r2`.
pub fn roster_rows() -> Vec<String> {
    (0..3).map(|i| format!("r{i}")).collect()
}

/// A three-row list.
pub fn roster_list(
) -> openapp_widgets::ListView<openapp_model::VecModel<String>, openapp_widgets::Text> {
    openapp_widgets::list_view(
        openapp_model::VecModel::from(roster_rows()),
        |s: &String, _| text(s.clone()),
    )
}

/// An open two-row command palette.
pub fn roster_palette() -> openapp_widgets::CommandPalette<String> {
    openapp_widgets::command_palette(Signal::new(true))
        .items(Signal::new(vec!["Open".to_string(), "Close".to_string()]))
}

/// A two-row menu panel.
pub fn roster_menu() -> openapp_widgets::Menu {
    openapp_widgets::Menu::new(vec![
        MenuItem::item(
            "Open",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.styleable_fixtures.rs:202",
            openapp_signals::Event::new(),
        ),
        MenuItem::item(
            "Close",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.styleable_fixtures.rs:203",
            openapp_signals::Event::new(),
        ),
    ])
}

/// A root with rows `r0`..`r2` (expanded).
pub struct RosterNode(&'static str, Vec<RosterNode>);

impl openapp_widgets::TreeNode for RosterNode {
    fn label(&self) -> &str {
        self.0
    }
    fn children(&self) -> &[Self] {
        &self.1
    }
    fn id(&self) -> openapp_widgets::TreeNodeId {
        openapp_widgets::TreeNodeId::from_hash(&self.0)
    }
}

/// An expanded three-row tree in a box of exactly its rows.
pub fn roster_tree() -> openapp_widgets::Tree<openapp_widgets::TreeNodeModel<RosterNode>> {
    openapp_widgets::Tree::from_root(RosterNode(
        "root",
        vec![RosterNode("r1", vec![]), RosterNode("r2", vec![])],
    ))
    .expanded(Signal::new(std::collections::HashSet::from([
        openapp_widgets::TreeNodeId::from_hash(&"root"),
    ])))
    .row_height(22.0)
    .height(66.0)
}

/// A one-column Miller view over [`roster_rows`].
pub fn roster_columns() -> openapp_widgets::ColumnView<openapp_model::MapTreeModel<u32, String>> {
    let mut model = openapp_model::MapTreeModel::new(9u32, "root".to_owned());
    for (id, label) in roster_rows().into_iter().enumerate() {
        model.insert_child(9, id as u32, label).unwrap();
    }
    openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
}

/// A one-column table over [`roster_rows`].
pub struct RosterTable {
    rows: Vec<String>,
    columns: Vec<openapp_model::ColumnSpec<u8>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl openapp_model::TableModel for RosterTable {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        self.rows.len()
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        self.rows.get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for RosterTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A three-row, one-column table whose cells show their row.
pub fn roster_table() -> openapp_widgets::TableView<RosterTable> {
    openapp_widgets::table_view(RosterTable {
        rows: roster_rows(),
        columns: vec![openapp_model::ColumnSpec::new(
            0,
            "Name".to_string(),
            openapp_model::ColumnWidth::Fixed(160.0),
        )],
        notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
    })
    .cell_template(|_, _, s: &String| text(s.clone()))
}

use crate::census_identities;
use openapp_widget::build_arena::detached_build;

/// The populated document-editor instances the slot census mounts too.
#[path = "canvas_editor_fixtures.rs"]
mod canvas_editor_fixtures;

pub fn roster() -> Vec<Case> {
    let identities = census_identities::styleable();
    census_identities::reconcile_factory_match(
        include_str!("styleable_fixtures.rs"),
        "fixture",
        &identities,
    );
    identities
        .into_iter()
        .map(|name| {
            fixture(&name)
                .unwrap_or_else(|| panic!("{name}: missing Styleable declaration fixture"))
        })
        .collect()
}

fn fixture(name: &str) -> Option<Case> {
    match name {
        "Slider" => Some(Case {
            name: "Slider",
            primary: Some((
                PrimaryGeometry::SliderThumb,
                openapp_style::GroundRole::Primary,
            )),
            supports: |t| openapp_widgets::slider(Signal::new(0.35)).supports(t),
            build: |d| Box::new(apply(openapp_widgets::slider(Signal::new(0.35)), d)),
        }),
        "RangeSlider" => Some(Case {
            name: "RangeSlider",
            primary: Some((
                PrimaryGeometry::RangeThumbs,
                openapp_style::GroundRole::Primary,
            )),
            supports: |t| openapp_widgets::range_slider(Signal::new((0.25, 0.75))).supports(t),
            build: |d| {
                Box::new(apply(
                    openapp_widgets::range_slider(Signal::new((0.25, 0.75))),
                    d,
                ))
            },
        }),
        "Dial" => Some(Case {
            name: "Dial",
            primary: Some((
                PrimaryGeometry::DialIndicator,
                openapp_style::GroundRole::Primary,
            )),
            supports: |t| openapp_widgets::dial(Signal::new(0.35)).supports(t),
            build: |d| Box::new(apply(openapp_widgets::dial(Signal::new(0.35)), d)),
        }),
        "Button" => Some(Case {
            name: "Button",
            primary: None,
            supports: |t| button("OK").supports(t),
            build: |d| Box::new(apply(button("OK"), d)),
        }),
        "ToggleButton" => Some(Case {
            name: "ToggleButton",
            primary: None,
            supports: |t| toggle_button("Bold", Signal::new(false)).supports(t),
            build: |d| Box::new(apply(toggle_button("Bold", Signal::new(false)), d)),
        }),
        "Checkbox" => Some(Case {
            name: "Checkbox",
            primary: None,
            supports: |t| checkbox("Enable", Signal::new(false)).supports(t),
            build: |d| Box::new(apply(checkbox("Enable", Signal::new(false)), d)),
        }),
        "Switch" => Some(Case {
            name: "Switch",
            primary: None,
            supports: |t| switch(Signal::new(false)).supports(t),
            build: |d| Box::new(apply(switch(Signal::new(false)), d)),
        }),
        "RadioGroup" => Some(Case {
            // styleable-adoption family 1 — a radio group had NO style storage
            // at all before this card, which is why the Painter-derived
            // surface scan named it the moment it stopped asking only about
            // rectangles. Two options so the roster drives a group, not a
            // degenerate one-option control.
            name: "RadioGroup",
            primary: None,
            supports: |t| radio_group(Signal::new(0u8)).supports(t),
            build: |d| {
                Box::new(apply(
                    radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"),
                    d,
                ))
            },
        }),
        "SegmentedControl" => Some(Case {
            name: "SegmentedControl",
            primary: None,
            supports: |t| segmented_control(Signal::new(0u8)).supports(t),
            build: |d| {
                Box::new(apply(
                    segmented_control(Signal::new(0u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B"),
                    d,
                ))
            },
        }),
        "Combobox" => Some(Case {
            name: "Combobox",
            primary: None,
            supports: |t| combobox::<String>(Signal::new("ap".to_string())).supports(t),
            build: |d| Box::new(apply(combobox::<String>(Signal::new("ap".to_string())), d)),
        }),
        "FontPicker" => Some(Case {
            name: "FontPicker",
            primary: None,
            supports: |t| font_picker(Signal::new("Helvetica".to_string())).supports(t),
            build: |d| Box::new(apply(font_picker(Signal::new("Helvetica".to_string())), d)),
        }),
        "MenuButton" => Some(Case {
            name: "MenuButton",
            primary: None,
            supports: |t| menu_button(menu_def()).supports(t),
            build: |d| Box::new(apply(menu_button(menu_def()), d)),
        }),
        "SplitButton" => Some(Case {
            name: "SplitButton",
            primary: None,
            supports: |t| split_button(Signal::new(false), menu_def()).supports(t),
            build: |d| Box::new(apply(split_button(Signal::new(false), menu_def()), d)),
        }),
        "TextFieldBuilder" => Some(Case {
            name: "TextFieldBuilder",
            primary: None,
            supports: |t| text_field(model()).supports(t),
            build: |d| Box::new(apply(text_field(model()), d).build()),
        }),
        "TextAreaBuilder" => Some(Case {
            name: "TextAreaBuilder",
            primary: None,
            supports: |t| text_area(model()).supports(t),
            build: |d| Box::new(apply(text_area(model()), d).build()),
        }),
        "RichTextFieldBuilder" => Some(Case {
            name: "RichTextFieldBuilder",
            primary: None,
            supports: |t| rich_text_field(styled_model()).supports(t),
            build: |d| Box::new(apply(rich_text_field(styled_model()), d).build()),
        }),
        "RichTextAreaBuilder" => Some(Case {
            name: "RichTextAreaBuilder",
            primary: None,
            supports: |t| rich_text_area(styled_model()).supports(t),
            build: |d| Box::new(apply(rich_text_area(styled_model()), d).build()),
        }),
        "Container" => Some(Case {
            name: "Container",
            primary: None,
            supports: |t| container().supports(t),
            build: |d| Box::new(apply(container().body(text("boxed")), d)),
        }),
        "ScrollArea" => Some(Case {
            name: "ScrollArea",
            primary: None,
            supports: |t| {
                openapp_widget::build_arena::detached_build(|| {
                    openapp_widgets::scroll_area(column().child(text("a"))).supports(t)
                })
            },
            build: |d| {
                Box::new(apply(
                    openapp_widgets::scroll_area(column().child(text("a")).child(text("b"))),
                    d,
                ))
            },
        }),
        "Row" => Some(Case {
            name: "Row",
            primary: None,
            supports: |t| row().supports(t),
            build: |d| Box::new(apply(row().child(text("a")).child(text("b")), d)),
        }),
        "Column" => Some(Case {
            name: "Column",
            primary: None,
            supports: |t| column().supports(t),
            build: |d| Box::new(apply(column().child(text("a")).child(text("b")), d)),
        }),
        "GroupBox" => Some(Case {
            name: "GroupBox",
            primary: None,
            supports: |t| group_box("Title").supports(t),
            build: |d| Box::new(apply(group_box("Title").body(text("body")), d)),
        }),
        "DisclosureGroup" => Some(Case {
            name: "DisclosureGroup",
            primary: None,
            supports: |t| openapp_widgets::disclosure_group("More", Signal::new(false)).supports(t),
            build: |d| {
                Box::new(apply(
                    openapp_widgets::disclosure_group("More", Signal::new(false)),
                    d,
                ))
            },
        }),
        "SelectableRow" => Some(Case {
            name: "SelectableRow",
            primary: None,
            supports: |t| {
                openapp_widget::build_arena::detached_build(|| {
                    openapp_widgets::selectable_row(text("Row")).supports(t)
                })
            },
            build: |d| Box::new(apply(openapp_widgets::selectable_row(text("Row")), d)),
        }),
        "Sidebar" => Some(Case {
            name: "Sidebar",
            primary: None,
            supports: |t| {
                openapp_widget::build_arena::detached_build(|| {
                    openapp_widgets::sidebar(column().child(text("nav"))).supports(t)
                })
            },
            build: |d| {
                Box::new(apply(
                    openapp_widgets::sidebar(column().child(text("nav"))),
                    d,
                ))
            },
        }),
        "TabPanel" => Some(Case {
            name: "TabPanel",
            primary: None,
            supports: |t| openapp_widget::build_arena::detached_build(|| roster_tabs().supports(t)),
            build: |d| Box::new(apply(roster_tabs(), d)),
        }),
        "Breadcrumb" => Some(Case {
            name: "Breadcrumb",
            primary: None,
            supports: |t| roster_crumbs().supports(t),
            build: |d| Box::new(apply(roster_crumbs(), d)),
        }),
        "ListView" => Some(Case {
            name: "ListView",
            primary: None,
            supports: |t| roster_list().supports(t),
            build: |d| Box::new(apply(roster_list(), d)),
        }),
        "TableView" => Some(Case {
            name: "TableView",
            primary: None,
            supports: |t| roster_table().supports(t),
            build: |d| Box::new(apply(roster_table(), d)),
        }),
        "Menu" => Some(Case {
            name: "Menu",
            primary: None,
            supports: |t| roster_menu().supports(t),
            build: |d| Box::new(apply(roster_menu(), d)),
        }),
        "CommandPalette" => Some(Case {
            name: "CommandPalette",
            primary: None,
            supports: |t| roster_palette().supports(t),
            build: |d| Box::new(apply(roster_palette(), d)),
        }),
        "Tree" => Some(Case {
            name: "Tree",
            primary: None,
            supports: |t| roster_tree().supports(t),
            build: |d| Box::new(apply(roster_tree(), d)),
        }),
        "ColumnView" => Some(Case {
            name: "ColumnView",
            primary: None,
            supports: |t| roster_columns().supports(t),
            build: |d| Box::new(apply(roster_columns(), d)),
        }),
        "Toolbar" => Some(Case {
            name: "Toolbar",
            primary: None,
            supports: |t| toolbar().supports(t),
            build: |d| Box::new(apply(toolbar().child(button("A")), d)),
        }),
        "Text" => Some(Case {
            name: "Text",
            primary: None,
            supports: |t| text("Hello").supports(t),
            build: |d| Box::new(apply(text("Hello"), d)),
        }),
        "Icon" => Some(Case {
            name: "Icon",
            primary: None,
            supports: |t| icon(glyph()).supports(t),
            build: |d| Box::new(apply(icon(glyph()), d)),
        }),
        "Avatar" => Some(Case {
            name: "Avatar",
            primary: None,
            supports: |target| openapp_widgets::avatar("JS").supports(target),
            build: |decl| Box::new(apply(openapp_widgets::avatar("JS").size(48.0), decl)),
        }),
        "ImageWidget" => Some(Case {
            // A VALID translucent bitmap: padding can move actual content,
            // and background remains visible through it. Invalid bytes made
            // padding falsely red; an opaque full-bleed bitmap hides background.
            name: "ImageWidget",
            primary: None,
            supports: |t| {
                image(openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
                    &[0u8][..],
                )))
                .supports(t)
            },
            build: |d| {
                Box::new(apply(
                    image(openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
                        include_bytes!("../style_support/image_witness_48x24.png").as_slice(),
                    )))
                    .width(40.0)
                    .height(20.0),
                    d,
                ))
            },
        }),
        "CalendarView" => Some(Case {
            name: "CalendarView",
            primary: None,
            supports: |t| openapp_widgets::calendar_view(Signal::new(calendar_date())).supports(t),
            build: |d| {
                Box::new(apply(
                    openapp_widgets::calendar_view(Signal::new(calendar_date())),
                    d,
                ))
            },
        }),
        "ColorPicker" => Some(Case {
            name: "ColorPicker",
            primary: None,
            supports: |t| {
                openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66))).supports(t)
            },
            build: |d| {
                Box::new(apply(
                    openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66))),
                    d,
                ))
            },
        }),
        "DateTimePicker" => Some(Case {
            name: "DateTimePicker",
            primary: None,
            // A composite: building it outside a session would adopt its halves nowhere.
            supports: |t| {
                openapp_widget::build_arena::detached_build(|| {
                    openapp_widgets::date_time_picker(Signal::new(date_time())).supports(t)
                })
            },
            build: |d| {
                Box::new(apply(
                    openapp_widgets::date_time_picker(Signal::new(date_time())),
                    d,
                ))
            },
        }),
        "LcdDisplay" => Some(Case {
            name: "LcdDisplay",
            primary: None,
            supports: |t| lcd_display("42").supports(t),
            build: |d| Box::new(apply(lcd_display("42"), d)),
        }),
        "CodeArea" => Some(Case {
            name: "CodeArea",
            primary: None,
            supports: |t| code_area(model()).supports(t),
            build: |d| Box::new(apply(code_area(model()), d)),
        }),
        "RichDocArea" => Some(Case {
            name: "RichDocArea",
            primary: None,
            supports: |t| rich_doc_area().supports(t),
            build: |d| Box::new(apply(rich_doc_area(), d)),
        }),
        "Badge" => Some(Case {
            name: "Badge",
            primary: None,
            supports: |t| badge(3u32).supports(t),
            build: |d| Box::new(apply(badge(3u32), d)),
        }),
        "Chip" => Some(Case {
            name: "Chip",
            primary: None,
            supports: |t| chip("Tag").supports(t),
            build: |d| Box::new(apply(chip("Tag"), d)),
        }),
        "DatePicker" => Some(Case {
            name: "DatePicker",
            primary: None,
            supports: |t| date_picker(Signal::new(Some(calendar_date()))).supports(t),
            build: |d| Box::new(apply(date_picker(Signal::new(Some(calendar_date()))), d)),
        }),
        "Dropdown" => Some(Case {
            name: "Dropdown",
            primary: None,
            supports: |t| dropdown(Signal::new("a")).option("a", "Apple").supports(t),
            build: |d| Box::new(apply(dropdown(Signal::new("a")).option("a", "Apple"), d)),
        }),
        "NumberField" => Some(Case {
            name: "NumberField",
            primary: None,
            supports: |t| number_field(Signal::new(Some(5.0_f64))).supports(t),
            build: |d| Box::new(apply(number_field(Signal::new(Some(5.0_f64))), d)),
        }),
        "SearchField" => Some(Case {
            name: "SearchField",
            primary: None,
            supports: |t| {
                openapp_widgets::search_field(Signal::new("query".to_string())).supports(t)
            },
            build: |d| {
                Box::new(apply(
                    openapp_widgets::search_field(Signal::new("query".to_string())),
                    d,
                ))
            },
        }),
        "ColorWell" => Some(Case {
            name: "ColorWell",
            primary: None,
            supports: |t| color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))).supports(t),
            build: |d| {
                Box::new(apply(
                    color_well(Signal::new(Some(Color::rgb(0x33, 0x99, 0x66)))),
                    d,
                ))
            },
        }),
        "TimePicker" => Some(Case {
            name: "TimePicker",
            primary: None,
            supports: |t| {
                time_picker(Signal::new(openapp_widgets::Time::from_hms(10, 30, 0))).supports(t)
            },
            build: |d| {
                Box::new(apply(
                    time_picker(Signal::new(openapp_widgets::Time::from_hms(10, 30, 0))),
                    d,
                ))
            },
        }),
        "DiffView" => Some(Case {
            name: "DiffView",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::diff().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::diff(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "InfiniteScroll" => Some(Case {
            name: "InfiniteScroll",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::paging().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::paging(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "KanbanBoard" => Some(Case {
            name: "KanbanBoard",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::board().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::board(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "NodeGraph" => Some(Case {
            name: "NodeGraph",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::graph().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::graph(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "PivotView" => Some(Case {
            name: "PivotView",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::pivot().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::pivot(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "PrintPreview" => Some(Case {
            name: "PrintPreview",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::preview().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::preview(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "SchedulerView" => Some(Case {
            name: "SchedulerView",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::scheduler().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::scheduler(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "TimelineView" => Some(Case {
            name: "TimelineView",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::timeline().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::timeline(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        "TokenField" => Some(Case {
            name: "TokenField",
            primary: None,
            supports: |t| detached_build(|| canvas_editor_fixtures::tokens().supports(t)),
            build: |d| {
                Box::new(
                    apply(canvas_editor_fixtures::tokens(), d)
                        .width(600.)
                        .height(360.),
                )
            },
        }),
        _ => None,
    }
}
