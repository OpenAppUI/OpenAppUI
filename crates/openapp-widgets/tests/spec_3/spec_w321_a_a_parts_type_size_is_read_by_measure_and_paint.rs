//! **w3-21 — a part's type size is read by measure AND paint, through one
//! resolver.**
//!
//! Card `w3-21` retired the 17 private `*_font_size` builders (and the
//! window-level `FindBarTypography`) onto kind-typed parts: a sub-label with no
//! box of its own is a `LabelStyle` (ink + type size); a part that paints a box
//! AND a text run is one `InkSurfaceStyle` (box + ink + size). The coordinator's
//! addendum (2026-09-29): a part's type size is a LAYOUT input — the size the
//! label is measured at and the size it is painted at come from one resolver.
//!
//! One row per door. For each, with the part's size at 10 px and at 26 px:
//! - PAINT: the label is painted at exactly the part's size;
//! - MEASURE: an extent the layout derives from the label (a sibling's
//!   position, a row pitch, a band, a caret line box) moves with it.
//!
//! A part that reached paint only leaves the measured extent where it was; a
//! part that reached measure only paints the stock size. AP#18 turns each leg
//! RED with its own sabotage. One more arm: a `TypeStep` part follows the
//! consuming node's ramp.
//!
//! These doors are new with the card, so this leg cannot be RED on its base
//! (the AP#15 idiom); the registered conf_3 / conf_5 arms are the base's RED.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::{ColumnSpec, ColumnWidth, TableChange, TableModel};
use openapp_paint::test_support::mock::{MockPainter, ParagraphRecord};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::{Theme, TypeStep};
use openapp_widget::{LabelStyle, Widget, WidgetApp};
use openapp_widgets::{
    button, column, combobox, dialog, disclosure_group, dropdown, font_picker, form_dialog,
    modal_dialog, notification_banner, row, tab_panel, table_view, text, text_field_bound,
    FormError, FormField, FormFieldKind, FormFields,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 800.0,
    height: 600.0,
};
const SMALL: f32 = 10.0;
const BIG: f32 = 26.0;
const PROBE: &str = "PROBE";

type H = HeadlessHarness<WidgetApp>;

fn mount(theme: Theme, build: impl Fn() -> Box<dyn Widget> + 'static) -> H {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(build())).theme(Signal::new(theme.clone()));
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

/// The paragraphs a FULL frame paints: a 1 px viewport change and back forces
/// every node to repaint (a settled frame paints only its damage).
fn painted(h: &mut H) -> Vec<ParagraphRecord> {
    SignalRuntime::flush();
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let mut p = MockPainter::default();
    rt.tick(
        &[],
        Size {
            width: WIN.width,
            height: WIN.height + 1.0,
        },
        &mut p,
    );
    let mut p = MockPainter::default();
    rt.tick(&[], WIN, &mut p);
    p.paragraph_records
}

fn text_of(r: &ParagraphRecord) -> Option<String> {
    r.cache_key
        .as_ref()
        .map(|k| k.paragraph_inputs_for_test().0.to_string())
}

/// The painted size of the first paragraph reading `label`.
fn size_of(records: &[ParagraphRecord], label: &str) -> Option<f32> {
    records
        .iter()
        .find(|r| text_of(r).as_deref() == Some(label))
        .and_then(|r| r.cache_key.as_ref())
        .map(|k| k.paragraph_inputs_for_test().2 as f32 / 100.0)
}

/// The painted origin `(x, y)` of the first paragraph reading `label`.
fn origin_of(records: &[ParagraphRecord], label: &str) -> Option<(f32, f32)> {
    records
        .iter()
        .find(|r| text_of(r).as_deref() == Some(label))
        .map(|r| (r.origin.x, r.origin.y))
}

/// What a row observes at one part size: the painted label size and the
/// measured extent.
type Observe = Box<dyn Fn(LabelStyle) -> (Option<f32>, Option<f32>)>;

fn part(size: f32) -> LabelStyle {
    LabelStyle::new().font_size(size)
}

/// The same text run as a box-and-text part (its box unset).
fn ink(label: LabelStyle) -> openapp_widget::InkSurfaceStyle {
    {
        let mut v = openapp_widget::InkSurfaceStyle::default();
        v.color = label.color;
        v.font_size = label.font_size;
        v
    }
}
/// The banner action's pill has no padding of its own (api-h3: `InkFillStyle`).
fn ink_fill(label: LabelStyle) -> openapp_widget::InkFillStyle {
    {
        let mut v = openapp_widget::InkFillStyle::default();
        v.color = label.color;
        v.font_size = label.font_size;
        v
    }
}

/// A form of two text fields: "Name" with the help line "Hint", then "Other".
struct TwoFields;
impl FormFields for TwoFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new(
                "Name",
                FormFieldKind::text(Signal::new(String::new())),
                false,
            )
            .help_text("Hint"),
            FormField::new(
                "Other",
                FormFieldKind::text(Signal::new(String::new())),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct NameCol;

#[derive(Clone)]
struct Names {
    columns: Rc<Vec<ColumnSpec<NameCol>>>,
    notifier: openapp_model::Notifier<TableChange>,
}
impl Names {
    fn new() -> Self {
        Self {
            columns: Rc::new(vec![ColumnSpec::new(
                NameCol,
                "Name".to_string(),
                ColumnWidth::Fixed(200.0),
            )]),
            notifier: openapp_model::Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for Names {
    type Item = String;
    type ColumnId = NameCol;
    fn row_count_untracked(&self) -> usize {
        2
    }
    fn columns_untracked(&self) -> &[ColumnSpec<NameCol>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: NameCol) -> Option<String> {
        Some(format!("r{row}"))
    }
}
impl openapp_model::ModelPublisher for Names {
    type Change = TableChange;
    fn notifier(&self) -> openapp_model::Notifier<TableChange> {
        self.notifier.clone()
    }
}

/// A row whose measured extent is where `anchor` (a paragraph laid out after
/// the label inside the widget) is painted, on `axis` (0: x, 1: y).
fn anchor_row(
    name: &'static str,
    label: &'static str,
    anchor: &'static str,
    axis: u8,
    build: impl Fn(LabelStyle) -> Box<dyn Widget> + 'static,
) -> (&'static str, Observe) {
    let build = Rc::new(build);
    (
        name,
        Box::new(move |style| {
            let build = Rc::clone(&build);
            let mut h = mount(Theme::light(), move || build(style.clone()));
            let records = painted(&mut h);
            let extent = origin_of(&records, anchor).map(|(x, y)| if axis == 0 { x } else { y });
            (size_of(&records, label), extent)
        }),
    )
}

/// A popup row host: open it by clicking its trigger, then the extent is the
/// rows' pitch (the second row's y minus the first's).
fn popup_row(
    name: &'static str,
    first: &'static str,
    second: &'static str,
    build: impl Fn(LabelStyle) -> Box<dyn Widget> + 'static,
) -> (&'static str, Observe) {
    let build = Rc::new(build);
    (
        name,
        Box::new(move |style| {
            let build = Rc::clone(&build);
            let mut h = mount(Theme::light(), move || {
                Box::new(column().child_boxed(build(style.clone())))
            });
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Point::new(20.0, 10.0);
                let h: &mut H = __w606_input_0;
                let at: Point = __w606_input_1;

                let rt = h
                    .app_mut()
                    .runtime_mut(WindowId::MAIN)
                    .expect("MAIN runtime");
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                {
                    let __w606_frame_count: u64 = 4;
                    let _ = h.now();
                    for _ in 0..__w606_frame_count {
                        let _ = h.tick();
                    }
                };
            };
            let records = painted(&mut h);
            let pitch = origin_of(&records, second)
                .zip(origin_of(&records, first))
                .map(|(b, a)| b.1 - a.1);
            (size_of(&records, first), pitch)
        }),
    )
}

/// A FindBar part through the WINDOW door (`set_find_bar_styles`): the painted
/// size of the paragraph that starts inside `region`'s x-range (and reads
/// `label`, when one is given), and the measured extent `extent` reads.
fn find_row(
    name: &'static str,
    label: &'static str,
    region: openapp_widget::FindBarRegion,
    styles: fn(LabelStyle) -> openapp_widget::FindBarStyles,
    extent: fn(&mut openapp_widget::Runtime) -> Option<f32>,
) -> (&'static str, Observe) {
    (
        name,
        Box::new(move |style| {
            let mut h = mount(Theme::light(), || {
                Box::new(
                    column().child(text_field_bound(Signal::new("a haystack".to_owned())).build()),
                )
            });
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            rt.set_find_bar(openapp_widgets::find_bar_surface);
            assert!(
                rt.set_find_bar_styles(styles(style)),
                "{name}: the presenter takes the styles"
            );
            {
                let __w606_input_0 = &mut *(rt);
                let rt: &mut openapp_widget::Runtime = __w606_input_0;
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Character("f".into()),
                        modifiers: Modifiers::NONE.with_accelerator(true).with_alt(true),
                        repeat: false,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: "a".into() }.build(),
                );
            };
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            if name.contains("replace_field") {
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: Key::Tab,
                        modifiers: Modifiers::NONE,
                        repeat: false,
                    }
                    .build(),
                );
                let _ = rt.dispatch_event(
                    &openapp_platform::input_recipe::TextInput { text: "Z".into() }.build(),
                );
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let records = painted(&mut h);
            let rt = h
                .app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime");
            let size = rt
                .find_bar_region_rect_for_test(region, true)
                .and_then(|rect| {
                    records
                        .iter()
                        .filter(|r| {
                            r.origin.x >= rect.origin.x - 1.0
                                && r.origin.x < rect.origin.x + rect.size.width
                        })
                        .find(|r| label.is_empty() || text_of(r).as_deref() == Some(label))
                        .and_then(|r| r.cache_key.as_ref())
                        .map(|k| k.paragraph_inputs_for_test().2 as f32 / 100.0)
                });
            (size, extent(rt))
        }),
    )
}

fn caret_height(rt: &mut openapp_widget::Runtime) -> Option<f32> {
    rt.focused_caret_window_rect_for_test()
        .map(|r| r.size.height)
}

fn rows() -> Vec<(&'static str, Observe)> {
    let shortcut = openapp_platform::Shortcut::new(Modifiers::CMD, Key::Character("s".into()));
    let glyph: &'static str = Box::leak(shortcut.to_string().into_boxed_str());
    vec![
        // The measured extent: a PROBE after the button, in a row (its x).
        anchor_row("Button::shortcut_style", glyph, PROBE, 0, move |s| {
            Box::new(
                row()
                    .child(button("Save").shortcut(shortcut.clone()).shortcut_style(s))
                    .child(text(PROBE)),
            )
        }),
        anchor_row("NotificationBanner::action_style", "Go", "Go", 0, |s| {
            Box::new(
                column().child(
                    notification_banner("Message")
                        .action("Go")
                        .action_style(ink_fill(s)),
                ),
            )
        }),
        popup_row("Combobox::row_label_style", "Alpha", "Bravo", |s| {
            Box::new(
                combobox::<String>(Signal::new(String::new()))
                    .options(Signal::new(vec!["Alpha".to_string(), "Bravo".to_string()]))
                    .option_label(|v: &String| v.clone())
                    .row_label_style(s),
            )
        }),
        popup_row("Dropdown::row_label_style", "Alpha", "Bravo", |s| {
            // "Pick" is the selected (trigger) label, so "Alpha" is a row only.
            Box::new(
                dropdown(Signal::new(2))
                    .option(0, "Alpha")
                    .option(1, "Bravo")
                    .option(2, "Pick")
                    .row_label_style(s),
            )
        }),
        popup_row("FontPicker::row_label_style", "Menlo", "Arial", |s| {
            Box::new(
                font_picker(Signal::new(String::new()))
                    .families(vec!["Menlo".into(), "Arial".into()])
                    .row_label_style(s),
            )
        }),
        anchor_row("Dialog::title_style", "Heading", "Body", 1, |s| {
            Box::new(column().child(dialog(text("Body")).title("Heading").title_style(s)))
        }),
        anchor_row("ModalDialog::title_style", "Heading", "Body", 1, |s| {
            Box::new(
                modal_dialog(Signal::new(true), text("Body"))
                    .title("Heading")
                    .title_style(s),
            )
        }),
        anchor_row("FormDialog::title_style", "Heading", "Name", 1, |s| {
            Box::new(
                form_dialog(Signal::new(true), TwoFields)
                    .title("Heading")
                    .title_style(s),
            )
        }),
        anchor_row("FormDialog::help_style", "Hint", "Other", 1, |s| {
            Box::new(form_dialog(Signal::new(true), TwoFields).help_style(s))
        }),
        anchor_row("TabPanel::tab_label_style", "One", "Body", 1, |s| {
            Box::new(
                tab_panel(Signal::new(0))
                    .tab(0, "One", text("Body"))
                    .tab(1, "Two", text("Else"))
                    .tab_label_style(s),
            )
        }),
        anchor_row(
            "DisclosureGroup::header_label_style",
            "Header",
            PROBE,
            1,
            |s| {
                Box::new(
                    column()
                        .child(disclosure_group("Header", Signal::new(false)).header_label_style(s))
                        .child(text(PROBE)),
                )
            },
        ),
        anchor_row("TableView::header_label_style", "Name", "r0", 1, |s| {
            Box::new(
                table_view(Names::new())
                    .cell_template(|_row, _col, name: &String| text(name.clone()))
                    .header_label_style(s),
            )
        }),
        find_row(
            "FindBarStyles::search_field",
            "a",
            openapp_widget::FindBarRegion::SearchField,
            |s| openapp_widget::FindBarStyles::default().with_search_field(ink(s)),
            caret_height,
        ),
        find_row(
            "FindBarStyles::replace_field",
            "Z",
            openapp_widget::FindBarRegion::ReplaceField,
            |s| openapp_widget::FindBarStyles::default().with_replace_field(ink(s)),
            caret_height,
        ),
        find_row(
            "FindBarStyles::counter",
            "",
            openapp_widget::FindBarRegion::Counter,
            |s| openapp_widget::FindBarStyles::default().with_counter(s),
            |rt| {
                rt.find_bar_region_rect_for_test(openapp_widget::FindBarRegion::Counter, true)
                    .map(|r| r.size.width)
            },
        ),
        find_row(
            "FindBarStyles::replace_button",
            "Replace",
            openapp_widget::FindBarRegion::ReplaceBtn,
            |s| openapp_widget::FindBarStyles::default().with_replace_button(ink(s)),
            |rt| {
                rt.find_bar_region_rect_for_test(openapp_widget::FindBarRegion::ReplaceBtn, true)
                    .map(|r| r.size.width)
            },
        ),
    ]
}

/// PAINT: every door's label is painted at its part's size.
#[test]
fn every_label_part_is_painted_at_its_size() {
    on_main(|| {
        let mut findings = Vec::new();
        for (door, observe) in rows() {
            for want in [SMALL, BIG] {
                match observe(part(want)).0 {
                    Some(got) if (got - want).abs() < 0.05 => {}
                    got => findings.push(format!(
                        "{door}: a {want} px part paints its label at {got:?}"
                    )),
                }
            }
        }
        assert!(
            findings.is_empty(),
            "a label part's size reaches PAINT:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// MEASURE: every door's measured extent moves with its part's size.
#[test]
fn every_label_parts_size_moves_what_the_layout_measures() {
    on_main(|| {
        let mut findings = Vec::new();
        for (door, observe) in rows() {
            let (small, big) = (observe(part(SMALL)).1, observe(part(BIG)).1);
            match small.zip(big) {
                Some((a, b)) if (b - a).abs() > 2.0 => {}
                _ => findings.push(format!(
                    "{door}: the measured extent does not follow the part \
                    ({SMALL} px → {small:?}, {BIG} px → {big:?})"
                )),
            }
        }
        assert!(
            findings.is_empty(),
            "a label part's size reaches MEASURE:\n  {}",
            findings.join("\n  ")
        );
    });
}

/// A `TypeStep` part is resolved at the CONSUMING node's ramp: a shortcut
/// part of `TypeStep::Title` under a ramp whose title is 30 paints at 30.
#[test]
fn a_type_step_part_follows_the_consuming_nodes_ramp() {
    on_main(|| {
        let shortcut = openapp_platform::Shortcut::new(Modifiers::CMD, Key::Character("s".into()));
        let glyph = shortcut.to_string();
        let mut theme = Theme::light();
        theme.type_scale.title = 30.0;
        let mut h = mount(theme, move || {
            Box::new(
                button("Save")
                    .shortcut(shortcut.clone())
                    .shortcut_style(LabelStyle::new().font_size(TypeStep::Title)),
            )
        });
        let got = size_of(&painted(&mut h), &glyph);
        assert!(
            got.is_some_and(|s| (s - 30.0).abs() < 0.05),
            "a `TypeStep::Title` shortcut part under a 30 px title ramp paints at {got:?}, want 30"
        );
    });
}
