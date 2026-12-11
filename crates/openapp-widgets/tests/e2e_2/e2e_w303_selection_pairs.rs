//! **The selection pair, the muted ink and the declared pills reach paint**
//! (card `w3-03`).
//!
//! Card `w3-03` made a selected row ONE look: the `selection` / `on_selection`
//! pair while its collection holds keyboard focus, the quiet inactive selection
//! otherwise — the page ink at the owner's 0x18, translucent, the row keeping
//! the page ink (`openapp_style::defaults::selected_row`),
//! overridable through each collection's `selected` slot (styleable-adoption
//! family 4 retired w3-03's `.selected_row_style(..)` part onto it). It
//! made every secondary ink ONE ground-aware reading
//! (`defaults::muted_ink`, the `muted_opacity` token on a brand ground), the
//! banner's action pill a DECLARED fill on the `.action_style(..)` part, and a
//! `MenuButton`'s open trigger its pack's `selected` rung.
//!
//! Each witness mounts the widget in a real `Runtime` under a brand whose
//! roles are sentinels, produces the state through the runtime (Tab for
//! focus), and reads the recorded paint: the fill colours and the ink each
//! label was shaped with.
//!
//! # Discriminator controls
//!
//! * The collection sweep asserts BOTH focus states per collection, so a
//!   collection that ignores its focus bit fails one of them, and one that
//!   never inks the row content fails the ink half.
//! * The override sweep uses colours no role carries, so a part that is not
//!   consulted shows the stock pair instead.
//! * The muted witness moves ONLY the token between two mounts.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_model::{
    ColumnSpec, ColumnWidth, MapTreeModel, Notifier, Selection, TableChange, TableModel,
    TreeChildren, TreeNavigation, VecModel,
};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::event::Key;
use openapp_platform::{Modifiers, Shortcut, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_style::defaults::WashState;
use openapp_style::{defaults, GroundRole, Styleable, Theme};
use openapp_widget::{pseudo, FillStyle, InkSurfaceStyle, Runtime, Widget};
use openapp_widgets::{
    button, column_view, list_view, menu_button, notification_banner, table_view, text,
    ButtonVariant, Severity, Tree,
};

use crate::common::on_main;

const VIEW: Size = Size {
    width: 480.0,
    height: 320.0,
};

/// Light, with every role a selected row can read replaced by a sentinel.
fn brand() -> Theme {
    let mut t = Theme::light();
    t.secondary = Color::rgb(0x5C, 0x3A, 0x8F);
    t.on_secondary = Color::rgb(0xC8, 0xE0, 0x14);
    t.selection = Color::rgb(0x1F, 0x8A, 0x5C);
    t.on_selection = Color::rgb(0xF2, 0x6B, 0xD0);
    // The page ink: the quiet selection is this ink at 0x18.
    t.on_background = Color::rgb(0x2B, 0x1D, 0x0E);
    t
}

/// The quiet (inactive) selected-row fill under `t` (card `w3-03`).
fn quiet(t: &Theme) -> Color {
    t.derived_selection_inactive().resolve(t)
}

/// A declared override no role carries.
const OVERRIDE_FILL: Color = Color::rgb(0x0E, 0x4C, 0xA3);
const OVERRIDE_INK: Color = Color::rgb(0xE3, 0x9A, 0x07);

fn packed(c: Color) -> u32 {
    (u32::from(c.r()) << 24) | (u32::from(c.g()) << 16) | (u32::from(c.b()) << 8) | u32::from(c.a())
}

fn hex(c: Color) -> String {
    format!("#{:08X}", packed(c))
}

// ─────────────────────────────────────────────────────────────────────────────
// MOUNT + RECORD
// ─────────────────────────────────────────────────────────────────────────────

/// Mount `build()` under `theme` and record its first frames. The runtime
/// repaints only damage, so each recording spans every tick it runs.
fn mount(theme: &Theme, build: impl FnOnce() -> Box<dyn Widget>) -> (Runtime, MockPainter) {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(theme.clone()));
    let root_widget = rt.scope_run(build);
    let (root, _) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    let mut p = MockPainter::default();
    for _ in 0..3 {
        rt.tick(&[], VIEW, &mut p);
    }
    (rt, p)
}

/// Deliver `events` and record the frames that repaint their damage.
fn frame(rt: &mut Runtime, events: &[UiEvent]) -> MockPainter {
    let mut p = MockPainter::default();
    rt.tick(events, VIEW, &mut p);
    for _ in 0..2 {
        rt.tick(&[], VIEW, &mut p);
    }
    p
}

fn tab() -> [UiEvent; 2] {
    [
        openapp_platform::input_recipe::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
        openapp_platform::input_recipe::KeyUp {
            key: Key::Tab,
            modifiers: Modifiers::NONE,
        }
        .build(),
    ]
}

/// Every solid fill colour the frame painted.
fn fills(p: &MockPainter) -> Vec<Color> {
    p.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { paint, .. } | PaintCall::FillRrect { paint, .. } => match paint {
                Paint::Solid(c) => Some(*c),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The packed ink the label `text` was shaped with, if it painted.
fn label_ink(p: &MockPainter, text: &str) -> Option<u32> {
    p.paragraph_records.iter().find_map(|rec| {
        let key = rec.cache_key.as_ref()?;
        let (t, _, _, rgba) = key.paragraph_inputs_for_test();
        (t == text).then_some(rgba)
    })
}

/// Every (text, packed ink) the frame shaped.
fn labels(p: &MockPainter) -> Vec<(String, u32)> {
    p.paragraph_records
        .iter()
        .filter_map(|rec| {
            let key = rec.cache_key.as_ref()?;
            let (t, _, _, rgba) = key.paragraph_inputs_for_test();
            Some((t.to_string(), rgba))
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// COLLECTION FIXTURES — each with one visible row selected.
// ─────────────────────────────────────────────────────────────────────────────

struct Collection {
    name: &'static str,
    type_name: &'static str,
    /// The selected row's label.
    selected_label: &'static str,
    build: fn(Option<InkSurfaceStyle>) -> Box<dyn Widget>,
}

/// The list's selected row, keyed by its item (card `w5-24`).
fn list_selection() -> Signal<Selection<String>> {
    Signal::new(Selection::single("lv-two".to_string()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Col;

struct Rows {
    columns: Vec<ColumnSpec<Col>>,
    notifier: Notifier<TableChange>,
}

impl TableModel for Rows {
    type Item = String;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        3
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<String> {
        Some(["tr0", "tr1", "tr2"][row].to_string())
    }
}

impl openapp_model::ModelPublisher for Rows {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

fn rows() -> Rows {
    Rows {
        columns: vec![ColumnSpec::new(Col, "Name", ColumnWidth::Fixed(160.0))],
        notifier: Notifier::<TableChange>::new(),
    }
}

/// The `ColumnView` model: a root with two children.
fn tree_model() -> MapTreeModel<u32, String> {
    let mut t = MapTreeModel::<u32, String>::new(0, "tree-root".into());
    t.insert_child(0, 1, "tree-alpha".into()).unwrap();
    t.insert_child(0, 2, "tree-beta".into()).unwrap();
    t
}

/// The `Tree` model — the same shape through `BasicTreeModel`.
#[derive(Clone)]
struct Node(&'static str, bool);

impl Node {
    fn label(&self) -> &str {
        self.0
    }
    fn is_expandable(&self) -> bool {
        self.1
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

struct Nodes {
    notifier: openapp_model::TreeNotifier,
    nodes: Vec<Node>,
}

impl TreeNavigation for Nodes {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, id: u32) -> TreeChildren<u32> {
        TreeChildren::dense(if id == 0 { vec![1, 2] } else { Vec::new() })
    }
}

impl openapp_model::ModelPublisher for Nodes {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for Nodes {
    type Item = Node;

    fn parent_untracked(&self, id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, id)
    }

    fn item_untracked(&self, id: u32) -> Option<Node> {
        let node: &Node = { &self.nodes[id as usize] };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, id: u32) -> bool {
        let node: &Node = { &self.nodes[id as usize] };
        node.is_expandable()
    }
}

fn nodes() -> Nodes {
    Nodes {
        notifier: Default::default(),
        nodes: vec![
            Node("tree-root", true),
            Node("tree-alpha", false),
            Node("tree-beta", false),
        ],
    }
}

/// The same override as a `selected` slot declaration (styleable-adoption
/// family 4): the part's fill and ink, field for field.
fn selected_slot(part: &InkSurfaceStyle) -> openapp_style::StyleProps {
    let mut style = openapp_style::Style::default();
    if let Some(fill) = &part.surface.background {
        style.background = Some(fill.get());
    }
    if let Some(ink) = &part.color {
        style.color = Some(ink.get());
    }
    style.into()
}

fn collections() -> Vec<Collection> {
    vec![
        Collection {
            name: "ListView",
            type_name: "ListView",
            selected_label: "lv-two",
            build: |part| {
                let lv = list_view(
                    VecModel::from(vec![
                        "lv-one".to_string(),
                        "lv-two".to_string(),
                        "lv-three".to_string(),
                    ]),
                    |s: &String, _| text(s.clone()),
                )
                .selection(list_selection(), |s: &String| s.clone());
                // styleable-adoption family 4 RE-POINT: the `selected` slot is
                // the one spelling of the selected-row look (the part retired).
                Box::new(match part {
                    Some(p) => lv.selected_style(selected_slot(&p)),
                    None => lv,
                })
            },
        },
        Collection {
            name: "TableView",
            type_name: "TableView",
            selected_label: "tr1",
            build: |part| {
                let tv = table_view(rows())
                    .cell_template(|_, _, s: &String| text(s.clone()))
                    .selection(
                        Signal::new(openapp_model::Selection::single(1)),
                        |table_row| table_row.index(),
                    );
                Box::new(match part {
                    Some(p) => tv.selected_style(selected_slot(&p)),
                    None => tv,
                })
            },
        },
        Collection {
            name: "Tree",
            type_name: "Tree",
            selected_label: "tree-root",
            build: |part| {
                let tree = Tree::new(nodes(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(0u32)));
                Box::new(match part {
                    Some(p) => tree.selected_style(selected_slot(&p)),
                    None => tree,
                })
            },
        },
        Collection {
            name: "ColumnView",
            type_name: "ColumnView",
            selected_label: "tree-alpha",
            build: |part| {
                let cv = column_view(tree_model(), openapp_widgets::TreeCell::display)
                    .selection(Signal::new(openapp_model::Selection::single(1u32)));
                Box::new(match part {
                    Some(p) => cv.selected_style(selected_slot(&p)),
                    None => cv,
                })
            },
        },
    ]
}

/// Mount `c` (with `part`), record the rest frame and the frame after Tab.
/// `Err` when Tab does not focus the collection node (a harness failure).
fn rest_and_focused(
    theme: &Theme,
    c: &Collection,
    part: Option<InkSurfaceStyle>,
) -> Result<(MockPainter, MockPainter), String> {
    let build = c.build;
    let (mut rt, rest) = mount(theme, move || build(part));
    let id = {
        rt.find(openapp_platform::query::Query::type_name(c.type_name))
            .first()
            .copied()
    }
    .ok_or_else(|| {
        format!(
            "{}: harness — no `{}` node in the mount",
            c.name, c.type_name
        )
    })?;
    let focused = frame(&mut rt, &tab());
    let bits = rt.arena().pseudo_state_bits(id);
    if bits & pseudo::FOCUS == 0 {
        return Err(format!(
            "{}: harness — Tab from a fresh mount did not focus the collection ({bits:#010b})",
            c.name
        ));
    }
    Ok((rest, focused))
}

/// The offender lines for one frame that must show `fill` + `ink` on the
/// selected row and NOT `absent_fill`.
fn check_row(
    out: &mut Vec<String>,
    c: &Collection,
    state: &str,
    p: &MockPainter,
    fill: Color,
    ink: Color,
    absent_fill: Option<Color>,
) {
    let painted = fills(p);
    if !painted.contains(&fill) {
        out.push(format!(
            "{} ({state}): the selected row does not fill {} — fills {:?}",
            c.name,
            hex(fill),
            painted.iter().map(|c| hex(*c)).collect::<Vec<_>>()
        ));
    }
    if let Some(absent) = absent_fill.filter(|a| painted.contains(a)) {
        out.push(format!(
            "{} ({state}): the frame still fills {} — the other focus state's look",
            c.name,
            hex(absent)
        ));
    }
    match label_ink(p, c.selected_label) {
        Some(got) if got == packed(ink) => {}
        Some(got) => out.push(format!(
            "{} ({state}): the selected row's label `{}` inks #{got:08X}, not {}",
            c.name,
            c.selected_label,
            hex(ink)
        )),
        None => out.push(format!(
            "{} ({state}): harness — the selected row's label `{}` never painted; labels {:?}",
            c.name,
            c.selected_label,
            labels(p)
        )),
    }
}

#[test]
fn a_selected_row_is_the_quiet_pair_at_rest_and_the_selection_pair_under_focus() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let t = brand();
        let mut out = Vec::new();
        for c in collections() {
            match rest_and_focused(&t, &c, None) {
                Err(e) => out.push(e),
                Ok((rest, focused)) => {
                    check_row(
                        &mut out,
                        &c,
                        "unfocused",
                        &rest,
                        // The quiet row keeps the PAGE ink by design, so this
                        // half pins the fill; the focused half pins the ink.
                        quiet(&t),
                        t.on_background,
                        Some(t.selection),
                    );
                    check_row(
                        &mut out,
                        &c,
                        "focused",
                        &focused,
                        t.selection,
                        t.on_selection,
                        None,
                    );
                }
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} selected-row look(s) off the ONE selection decision (`defaults::selected_row`: \
         the quiet inactive selection at rest, the `selection` pair while the collection \
         holds focus):\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

#[test]
fn a_declared_selected_row_style_wins_in_both_focus_states() {
    let offenders = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let t = brand();
        let part = || {
            InkSurfaceStyle::new()
                .background(OVERRIDE_FILL)
                .color(OVERRIDE_INK)
        };
        let mut out = Vec::new();
        for c in collections() {
            match rest_and_focused(&t, &c, Some(part())) {
                Err(e) => out.push(e),
                Ok((rest, focused)) => {
                    check_row(
                        &mut out,
                        &c,
                        "unfocused",
                        &rest,
                        OVERRIDE_FILL,
                        OVERRIDE_INK,
                        Some(quiet(&t)),
                    );
                    check_row(
                        &mut out,
                        &c,
                        "focused",
                        &focused,
                        OVERRIDE_FILL,
                        OVERRIDE_INK,
                        Some(t.selection),
                    );
                }
            }
        }
        out
    });
    assert!(
        offenders.is_empty(),
        "{} collection(s) whose declared `selected` slot does not reach the selected \
         row:\n  {}",
        offenders.len(),
        offenders.join("\n  ")
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// MUTED INK — the token on a brand ground
// ─────────────────────────────────────────────────────────────────────────────

/// The ink of a Primary button's shortcut hint (the one label that is not
/// `Save`).
fn primary_hint_ink(theme: &Theme) -> Option<u32> {
    let (_rt, p) = mount(theme, || {
        Box::new(
            button("Save")
                .variant(ButtonVariant::Primary)
                .shortcut(Shortcut::new(Modifiers::CMD, Key::Character("S".into()))),
        )
    });
    labels(&p)
        .into_iter()
        .find(|(t, _)| t != "Save")
        .map(|(_, ink)| ink)
}

#[test]
fn a_primary_buttons_shortcut_hint_is_on_primary_at_the_muted_token() {
    let got = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        [openapp_style::stock_literals::STOCK_MUTED_OPACITY, 0.3]
            .into_iter()
            .map(|opacity| {
                let mut t = brand();
                t.muted_opacity = opacity;
                let want = t.on_primary.with_alpha((opacity * 255.0).round() as u8);
                (opacity, primary_hint_ink(&t), packed(want))
            })
            .collect::<Vec<_>>()
    });
    for (opacity, ink, want) in got {
        assert_eq!(
            ink,
            Some(want),
            "a Primary button's shortcut hint must ink `on_primary` at the `muted_opacity` \
             token ({opacity}) — `defaults::muted_ink` on the BUTTON's ground; got {ink:?}, \
             want #{want:08X}"
        );
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// DECLARED PILLS — the banner action, the open MenuButton
// ─────────────────────────────────────────────────────────────────────────────

fn banner_fills(theme: &Theme, part: Option<FillStyle>) -> Vec<Color> {
    let (_rt, p) = mount(theme, move || {
        let b = notification_banner("Update ready")
            .level(Severity::Info)
            .action("Restart");
        Box::new(match part {
            Some(p) => b.action_style(openapp_widget::InkFillStyle::default().fill(p)),
            None => b,
        })
    });
    fills(&p)
}

#[test]
fn a_banner_action_pill_is_its_declared_fill_and_the_part_overrides_it() {
    let (stock, declared, t) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let t = brand();
        (
            banner_fills(&t, None),
            banner_fills(&t, Some(FillStyle::new().background(OVERRIDE_FILL))),
            t,
        )
    });
    let pill = defaults::banner_action_fill(GroundRole::Info).resolve(&t);
    assert!(
        stock.contains(&pill),
        "the stock action pill must fill `defaults::banner_action_fill` on the Info ground \
         ({}); fills {:?}",
        hex(pill),
        stock.iter().map(|c| hex(*c)).collect::<Vec<_>>()
    );
    assert!(
        declared.contains(&OVERRIDE_FILL) && !declared.contains(&pill),
        "`.action_style(background)` must REPLACE the stock pill fill; fills {:?}",
        declared.iter().map(|c| hex(*c)).collect::<Vec<_>>()
    );
}

#[test]
fn an_open_menu_button_wears_its_packs_selected_wash() {
    let (closed, open, t) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let t = brand();
        type OpenWriter = Box<dyn Fn(bool)>;
        let flag: std::rc::Rc<std::cell::RefCell<Option<OpenWriter>>> = Default::default();
        let slot = flag.clone();
        let (mut rt, closed) = mount(&t, move || {
            let mb = menu_button(openapp_platform_services::MenuDef::new(
                "File",
                vec![openapp_platform_services::MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.e2e_2.e2e_w303_selection_pairs.rs:651", openapp_signals::Event::new())],
            ));
            *slot.borrow_mut() = Some(Box::new(mb.open_writer_for_test()));
            Box::new(mb)
        });
        let closed = fills(&closed);
        (flag
            .borrow()
            .as_ref()
            .expect("the open writer was captured"))(true);
        let open = fills(&frame(&mut rt, &[]));
        (closed, open, t)
    });
    let wash = defaults::wash(&t, GroundRole::Surface, WashState::Pressed).resolve(&t);
    assert!(
        !closed.contains(&wash),
        "control: a closed trigger must not paint the open wash {}",
        hex(wash)
    );
    assert!(
        open.contains(&wash),
        "an open MenuButton trigger must paint its pack's `selected` rung — the pressed \
         wash on the surface ground ({}); fills {:?}",
        hex(wash),
        open.iter().map(|c| hex(*c)).collect::<Vec<_>>()
    );
}

// ─────────────────────────────────────────────────────────────────────────────
// DECLARED FILLS on new parts (C7) — the today mark, the chip dismiss disc
// ─────────────────────────────────────────────────────────────────────────────

/// Today — the ONE `CalendarDate::today()` `CalendarView` marks (heat 2 /
/// U6-1 c: the shared clock's date in the user's zone).
fn today() -> openapp_widgets::CalendarDate {
    openapp_widgets::CalendarDate::today()
}

fn calendar_fills(theme: &Theme, part: Option<FillStyle>) -> Vec<Color> {
    let (_rt, p) = mount(theme, move || {
        let cal = openapp_widgets::calendar_view(Signal::new(today()));
        Box::new(match part {
            Some(p) => cal.today_style(p),
            None => cal,
        })
    });
    fills(&p)
}

fn chip_fills(theme: &Theme, part: Option<FillStyle>) -> Vec<Color> {
    let (_rt, p) = mount(theme, move || {
        let c = openapp_widgets::chip("Tag").removable(true);
        Box::new(match part {
            Some(p) => c.dismiss_style(p),
            None => c,
        })
    });
    fills(&p)
}

/// Card `w3-03` (C7): the calendar's today mark and a chip's dismiss disc are
/// DECLARED fills on their own parts — the stock one is the role the part
/// declares (`calendar_today_fill`, `chip_dismiss_fill` of the chip's ground),
/// and the part's `background` replaces it.
#[test]
fn the_today_mark_and_the_dismiss_disc_are_declared_part_fills() {
    let (cal, cal_part, chip, chip_part, t) = on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let t = brand();
        let over = || Some(FillStyle::new().background(OVERRIDE_FILL));
        (
            calendar_fills(&t, None),
            calendar_fills(&t, over()),
            chip_fills(&t, None),
            chip_fills(&t, over()),
            t,
        )
    });
    let today = defaults::calendar_today_fill().resolve(&t);
    let disc = defaults::chip_dismiss_fill(GroundRole::Secondary).resolve(&t);
    let show = |v: &[Color]| v.iter().map(|c| hex(*c)).collect::<Vec<_>>();
    assert!(
        cal.contains(&today),
        "stock today mark {}; fills {:?}",
        hex(today),
        show(&cal)
    );
    assert!(
        cal_part.contains(&OVERRIDE_FILL) && !cal_part.contains(&today),
        "`.today_style(background)` must replace the today mark; fills {:?}",
        show(&cal_part)
    );
    assert!(
        chip.contains(&disc),
        "stock dismiss disc {}; fills {:?}",
        hex(disc),
        show(&chip)
    );
    assert!(
        chip_part.contains(&OVERRIDE_FILL) && !chip_part.contains(&disc),
        "`.dismiss_style(background)` must replace the disc; fills {:?}",
        show(&chip_part)
    );
}
