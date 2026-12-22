#![cfg(feature = "ui-testing")]
//! Everyday keyboard and pointer use of the stock widgets, driven through the
//! public harness: an edit keeps what the user did not touch, a refused or
//! default-valued entry is not lost, and an app's own write shows.
use std::{cell::RefCell, rc::Rc};

use openapp::{
    prelude::*,
    testing::{role, run, Ui},
    AxRole,
};

fn mount(body: impl Fn() -> Column + 'static) -> Ui {
    Ui::new(
        WidgetApp::new(move || WidgetApp::root(body())),
        Size {
            width: 900.0,
            height: 700.0,
        },
    )
}

fn number(label: &str) -> openapp::testing::Selector {
    role(AxRole::SpinButton).named(label)
}

fn select_all() -> (Modifiers, Key) {
    (Modifiers::ACCELERATOR, Key::Character("a".into()))
}

/// The word chord of the host: Option on a Mac, Ctrl elsewhere.
fn word() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers::ALT
    } else {
        Modifiers::ACCELERATOR
    }
}

// SEAM-TEST-TAXONOMY: cell=NUMBER-FIELD × L8; kind=mechanism-witness; mechanism=focusing a number field that shows a rounded value and leaving it writes nothing: the bound value keeps every digit, and a submit carries that value
#[test]
fn leaving_an_untouched_number_field_keeps_every_digit() {
    run(|| {
        let value = Signal::new(9.876_54_f64);
        let bound = value.clone();
        let submits = Rc::new(RefCell::new(Vec::new()));
        let log = submits.clone();
        let mut ui = mount(move || {
            let field = number_field(bound.clone())
                .precision(2)
                .accessibility_label("n");
            let log = log.clone();
            field.submitted().listen(move |v| log.borrow_mut().push(*v));
            column().child(field).child(button("next"))
        });
        ui.click(number("n"));
        ui.press(Key::Tab);
        assert_eq!(value.peek(), 9.876_54);
        assert!(
            submits.borrow().iter().all(|v| *v == Some(9.876_54)),
            "a submit carries the value as it is: {:?}",
            submits.borrow()
        );
        // An edit still commits at the field's precision.
        ui.click(number("n"));
        ui.chord(select_all().0, select_all().1);
        ui.type_text("5.432");
        ui.press(Key::Tab);
        assert_eq!(value.peek(), 5.432);
    });
}

// SEAM-TEST-TAXONOMY: cell=NUMBER-FIELD × L8; kind=mechanism-witness; mechanism=a number typed or pasted with spaces around it commits as that number instead of reverting
#[test]
fn a_number_with_spaces_around_it_is_that_number() {
    run(|| {
        for typed in ["42 ", " 42", "\u{a0}42\u{a0}"] {
            let value = Signal::new(1_i32);
            let bound = value.clone();
            let mut ui = mount(move || {
                column()
                    .child(number_field(bound.clone()).accessibility_label("n"))
                    .child(button("next"))
            });
            ui.click(number("n"));
            ui.chord(select_all().0, select_all().1);
            ui.type_text(typed);
            ui.press(Key::Tab);
            assert_eq!(value.peek(), 42, "typed {typed:?}");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=NUMBER-FIELD × L8; kind=mechanism-witness; mechanism=ArrowUp and ArrowDown step a focused number field by its step, from the text being typed, inside its bounds, without binary rounding noise
#[test]
fn arrow_keys_step_a_number_field() {
    run(|| {
        let value = Signal::new(0.1_f64);
        let bound = value.clone();
        let mut ui = mount(move || {
            column().child(
                number_field(bound.clone())
                    .step(0.1)
                    .max(0.6)
                    .accessibility_label("n"),
            )
        });
        ui.click(number("n"));
        ui.press(Key::ArrowUp);
        ui.press(Key::ArrowUp);
        assert_eq!(value.peek(), 0.3);
        ui.press(Key::ArrowDown);
        assert_eq!(value.peek(), 0.2);
        ui.chord(select_all().0, select_all().1);
        ui.type_text("0.5");
        for _ in 0..3 {
            ui.press(Key::ArrowUp);
        }
        assert_eq!(
            value.peek(),
            0.6,
            "steps from the typed 0.5 and stops at max"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=FILTER-BUILDER × L8; kind=mechanism-witness; mechanism=applying a filter whose operand editor shows its starting value (0, 0.0, off, first choice) takes that value as the operand; an empty text operand is still incomplete
#[test]
fn a_filter_takes_the_operand_it_shows() {
    let cases = [
        ("count", CellKind::Int, CellValue::Int(0)),
        ("price", CellKind::Float, CellValue::Float(0.0)),
        ("done", CellKind::Bool, CellValue::Bool(false)),
    ];
    run(move || {
        let apply = |kind: CellKind| {
            let rule = FilterRule::new(FilterNodeId::new(2), "x", FilterOperator::Equals, vec![]);
            let filter = Signal::new(
                FilterGroup::new(FilterNodeId::new(1), FilterLogic::And)
                    .children(vec![FilterNode::Rule(rule)]),
            );
            let bound = filter.clone();
            let slot = Rc::new(RefCell::new(None));
            let fill = slot.clone();
            let mut ui = mount(move || {
                let builder = filter_builder(bound.clone(), vec![FilterField::new("x", "X", kind)])
                    .expect("a valid field list");
                *fill.borrow_mut() = Some(builder.handle());
                builder.build()
            });
            ui.settle();
            let handle = slot.borrow().clone().expect("mounted");
            let applied = handle.apply().is_ok();
            ui.settle();
            match filter.peek().children[0].clone() {
                FilterNode::Rule(rule) => (applied, rule.operands),
                other => panic!("the rule is gone: {other:?}"),
            }
        };
        for (name, kind, shown) in cases {
            assert_eq!(apply(kind), (true, vec![shown]), "{name}");
        }
        assert_eq!(apply(CellKind::Text), (false, vec![]), "empty text");
    });
}

// SEAM-TEST-TAXONOMY: cell=CALENDAR-VIEW × L8; kind=mechanism-witness; mechanism=an app write to the bound date turns the calendar to that month; browsing with the header arrows still leaves the date alone
#[test]
fn a_calendar_follows_the_date_the_app_sets() {
    run(|| {
        let date = Signal::new(CalendarDate::from_ymd(2026, 1, 15));
        let bound = date.clone();
        let ui_date = date.clone();
        let mut ui = mount(move || column().child(calendar_view(bound.clone())));
        ui.settle();
        assert!(ui.tree().contains("January 1, 2026"), "{}", ui.tree());
        ui_date.set(CalendarDate::from_ymd(2026, 6, 15));
        ui.settle();
        assert!(ui.tree().contains("June 1, 2026"), "{}", ui.tree());
        assert_eq!(date.peek(), CalendarDate::from_ymd(2026, 6, 15));
    });
}

// SEAM-TEST-TAXONOMY: cell=TEXT-WORD × L8; kind=mechanism-witness; mechanism=the word chord with an arrow stops once per word in a text field and a text area, and with Backspace or Delete removes one word
#[test]
fn word_chords_move_and_delete_by_word_in_text_fields() {
    run(|| {
        for area in [false, true] {
            let text = Signal::new(String::from("one two three"));
            let bound = text.clone();
            let mut ui = mount(move || {
                if area {
                    column().child(text_area_bound(bound.clone()).build())
                } else {
                    column().child(text_field_bound(bound.clone()).build())
                }
            });
            ui.press(Key::Tab);
            ui.press(Key::End);
            ui.chord(word(), Key::ArrowLeft);
            ui.chord(word(), Key::ArrowLeft);
            ui.type_text("|");
            assert_eq!(text.peek(), "one |two three", "area {area}: two words left");
            ui.press(Key::Backspace);
            ui.chord(word(), Key::ArrowRight);
            ui.chord(word(), Key::ArrowRight);
            ui.type_text("!");
            assert_eq!(
                text.peek(),
                "one two three!",
                "area {area}: two words right"
            );
            ui.press(Key::Backspace);
            ui.chord(word(), Key::Backspace);
            assert_eq!(text.peek(), "one two ", "area {area}: delete back");
            ui.press(Key::Home);
            ui.chord(word(), Key::Delete);
            assert_eq!(text.peek(), " two ", "area {area}: delete forward");
            ui.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
            assert_eq!(text.peek(), "one two ", "area {area}: undo");
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=COMBOBOX × L8; kind=mechanism-witness; mechanism=choosing an option leaves the caret after the option's text, so the next Backspace removes its last letter
#[test]
fn choosing_a_combobox_option_leaves_the_caret_after_it() {
    run(|| {
        let text = Signal::new(String::new());
        let bound = text.clone();
        let mut ui = mount(move || {
            let options = Signal::new(vec!["Apple".to_owned(), "Banana".into()]);
            column().child(
                combobox::<String>(bound.clone())
                    .options(options.read_only())
                    .option_label(|s| s.clone())
                    .accessibility_label("fruit"),
            )
        });
        ui.click(role(AxRole::ComboBox));
        ui.type_text("an");
        ui.press(Key::ArrowDown);
        ui.press(Key::Enter);
        assert_eq!(text.peek(), "Banana");
        ui.press(Key::Backspace);
        assert_eq!(text.peek(), "Banan");
    });
}

// SEAM-TEST-TAXONOMY: cell=DROPDOWN × L8; kind=mechanism-witness; mechanism=a drop-down opened with the mouse keeps keyboard focus after Escape closes its list
#[test]
fn a_dropdown_opened_by_mouse_keeps_focus_after_escape() {
    run(|| {
        let value = Signal::new(2_i32);
        let mut ui = mount(move || {
            column().child(
                dropdown(value.clone())
                    .option(1, "One")
                    .option(2, "Two")
                    .accessibility_label("d"),
            )
        });
        ui.click(role(AxRole::ComboBox).named("d"));
        ui.press(Key::Escape);
        ui.expect(role(AxRole::ComboBox).named("d")).focused();
    });
}

// SEAM-TEST-TAXONOMY: cell=SHEET × L8; kind=mechanism-witness; mechanism=typing into a selected cell a million rows below the visible ones opens its editor off-screen without stopping the app
#[test]
fn typing_into_a_selected_cell_far_below_the_view_does_not_stop_the_app() {
    run(|| {
        let selection = Signal::new(Selection2D::default());
        let bound = selection.clone();
        let mut ui = mount(move || {
            let grid = SparseGridModel::new();
            grid.set_cell(
                CellAddr::new(0, 0),
                CellContent::Value(CellValue::from("Item")),
            );
            column().child(sheet_view(grid).selection(bound.clone()).height(300.0))
        });
        ui.press(Key::Tab);
        ui.press(Key::ArrowDown);
        let mut far = Selection2D::default();
        far.click(CellAddr::new(1_048_000, 0));
        selection.set(far);
        ui.settle();
        ui.type_text("5");
        ui.settle();
    });
}

// SEAM-TEST-TAXONOMY: cell=BORDER × L8; kind=mechanism-witness; mechanism=a dashed or dotted border on a rounded box paints instead of stopping the app
#[test]
fn a_dashed_border_on_a_rounded_box_paints() {
    run(|| {
        for style in [BorderStyle::Dashed, BorderStyle::Dotted] {
            let mut ui = mount(move || {
                let edge = Border::solid(2.0, Color::rgb(0, 0, 0)).with_style(style);
                column().child(
                    container()
                        .width(100.0)
                        .height(40.0)
                        .border(edge)
                        .corner_radius(8.0),
                )
            });
            ui.settle();
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=CHART × L8; kind=mechanism-witness; mechanism=a chart over the largest and smallest finite numbers draws instead of allocating without bound
#[test]
fn a_chart_of_the_largest_numbers_draws() {
    run(|| {
        for data in [vec![f64::MAX], vec![f64::MAX, f64::MIN], vec![1.0, 1e308]] {
            for bars in [false, true] {
                let data = data.clone();
                let mut ui = mount(move || {
                    let data = data.clone();
                    if bars {
                        column().child(bar_chart(data).height(200.0))
                    } else {
                        column().child(line_chart(data).height(200.0))
                    }
                });
                ui.settle();
            }
        }
    });
}
