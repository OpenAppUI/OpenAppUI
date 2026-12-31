//! What a press, a held key, a drag and the wheel do to a control: a held key
//! chooses once, a drag is no click, a disabled part of the window takes no
//! drag and no wheel, and a press that began beside the tabs selects none.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_civil::{CalendarDate, DateTime, Time};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Key, Modifiers, ScrollPhase, UiEvent};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Event, Signal};
use openapp_widget::{DragSourceDecl, DropDecl, Sizable as _, Widget, WidgetApp};
use openapp_widgets::{
    breadcrumb, button, column, combobox, command_palette, container, date_time_picker, dropdown,
    menu_button, number_field, reorderable_column, row, tab_panel, text, time_picker,
};

use crate::common::on_main;

type Harness = HeadlessHarness<WidgetApp>;

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> Harness {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(column().child(build())));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 500.0,
    })
    .unpainted()
    .install(app);
    frames(&mut h);
    h
}

fn frames(h: &mut Harness) {
    for _ in 0..4 {
        let _ = h.tick();
    }
}

fn key(h: &mut Harness, key: Key, repeat: bool) {
    let modifiers = Modifiers::NONE;
    let event = input_recipe::KeyDown {
        key,
        modifiers,
        repeat,
    };
    let _ = h.dispatch_event(&event.build());
    frames(h);
}

fn press(h: &mut Harness, which: Key) {
    key(h, which, false);
}

/// What the system sends while the key stays down.
fn hold(h: &mut Harness, which: Key) {
    for _ in 0..3 {
        key(h, which.clone(), true);
    }
}

fn rect_of(h: &Harness, name: &str) -> Rect {
    h.ax_hits()
        .into_iter()
        .find(|hit| hit.node.name.as_deref() == Some(name))
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("{name:?} is on the screen"))
}

fn centre_of(h: &Harness, name: &str) -> Point {
    let r = rect_of(h, name);
    Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

// ── Held keys ──────────────────────────────────────────────────────────────

#[test]
fn the_key_that_opens_a_menu_runs_no_command_while_it_is_held() {
    on_main(|| {
        for which in [Key::Enter, Key::Space] {
            let runs = Rc::new(Cell::new(0));
            let delete = Event::new();
            let (count, command) = (runs.clone(), delete.clone());
            let _listening = delete.subscribe(move |_| count.set(count.get() + 1));
            let mut h = mount(move || {
                let item = MenuItem::item("Delete", None, "delete", command.clone());
                Box::new(menu_button(MenuDef::new("Edit", vec![item])))
            });
            press(&mut h, Key::Tab);
            press(&mut h, which.clone());
            hold(&mut h, which.clone());
            assert_eq!((h.open_popup_count(), runs.get()), (1, 0), "{which:?} held");
            press(&mut h, Key::ArrowDown);
            press(&mut h, which.clone());
            hold(&mut h, which.clone());
            assert_eq!(runs.get(), 1, "{which:?} pressed on the command");
        }
    });
}

#[test]
fn the_key_that_opens_a_dropdown_leaves_it_open_and_chooses_when_pressed_again() {
    on_main(|| {
        for which in [Key::Enter, Key::Space] {
            let value = Signal::new(2u32);
            let bound = value.clone();
            let mut h = mount(move || {
                let sizes = dropdown(bound.clone()).option(1u32, "one");
                Box::new(sizes.option(2, "two").option(3, "three"))
            });
            press(&mut h, Key::Tab);
            press(&mut h, which.clone());
            hold(&mut h, which.clone());
            assert_eq!(h.open_popup_count(), 1, "{which:?} held");
            press(&mut h, Key::ArrowDown);
            press(&mut h, which.clone());
            assert_eq!((h.open_popup_count(), value.peek()), (0, 3), "{which:?}");
        }
    });
}

#[test]
fn a_held_enter_submits_a_combobox_once() {
    on_main(|| {
        let said = Rc::new(RefCell::new(Vec::new()));
        let heard = said.clone();
        let mut h = mount(move || {
            let words = vec!["apple".to_string(), "banana".to_string()];
            let field = combobox::<String>(Signal::new(String::new()))
                .options(Signal::new(words))
                .option_label(|word: &String| word.clone())
                .allow_freeform(true);
            let heard = heard.clone();
            field
                .submitted()
                .listen(move |text| heard.borrow_mut().push(text.clone()));
            Box::new(field)
        });
        press(&mut h, Key::Tab);
        // The list is open, with no row highlighted.
        h.type_str("a");
        frames(&mut h);
        press(&mut h, Key::Enter);
        hold(&mut h, Key::Enter);
        assert_eq!(*said.borrow(), ["a"]);
    });
}

#[test]
fn the_enter_that_opened_a_command_palette_runs_no_command() {
    on_main(|| {
        let ran = Rc::new(RefCell::new(Vec::new()));
        let heard = ran.clone();
        let mut h = mount(move || {
            let commands = vec!["Delete".to_string(), "Rename".to_string()];
            let palette = command_palette(Signal::new(true)).items(Signal::new(commands));
            let heard = heard.clone();
            palette
                .activated()
                .listen(move |command: &String| heard.borrow_mut().push(command.clone()));
            Box::new(palette)
        });
        press(&mut h, Key::ArrowDown);
        hold(&mut h, Key::Enter);
        assert!(ran.borrow().is_empty(), "held: {:?}", ran.borrow());
        press(&mut h, Key::Enter);
        assert_eq!(ran.borrow().len(), 1, "pressed");
    });
}

#[test]
fn a_held_enter_follows_a_breadcrumb_once() {
    on_main(|| {
        let went = Rc::new(Cell::new(0));
        let count = went.clone();
        let mut h = mount(move || {
            let path = Signal::new(vec!["Home", "Work", "Plans"]);
            let trail = breadcrumb(path, |step: &&str| step.to_string());
            let count = count.clone();
            trail.clicked().listen(move |_| count.set(count.get() + 1));
            Box::new(trail)
        });
        press(&mut h, Key::Tab);
        press(&mut h, Key::Enter);
        hold(&mut h, Key::Enter);
        assert_eq!(went.get(), 1);
    });
}

// ── Drags ──────────────────────────────────────────────────────────────────

/// A card that can be dragged, with a button in it, and how often each was
/// clicked.
fn dragged_card() -> (Harness, Rc<Cell<u32>>) {
    let clicks = Rc::new(Cell::new(0));
    let count = clicks.clone();
    let h = mount(move || {
        let (card_count, button_count) = (count.clone(), count.clone());
        let open = button("Open");
        open.clicked()
            .listen(move |_| button_count.set(button_count.get() + 1));
        let inside = column().child(text("Card")).child(open);
        let card = container().width(200.0).height(100.0).body(inside);
        card.clicked()
            .listen(move |_| card_count.set(card_count.get() + 1));
        Box::new(card.drag_source(DragSourceDecl::new(|_| 7u32)))
    });
    (h, clicks)
}

#[test]
fn a_drag_that_ends_where_it_began_is_no_click() {
    on_main(|| {
        for part in ["Card", "Open"] {
            let (mut h, clicks) = dragged_card();
            let at = centre_of(&h, part);
            let _ = h.click_at(at);
            frames(&mut h);
            assert_eq!(clicks.replace(0), 1, "control: a click on {part}");

            let _ = h.mouse_down(at);
            let _ = h.mouse_move(Point::new(at.x + 150.0, at.y + 120.0));
            let _ = h.mouse_move(at);
            let _ = h.mouse_up(at);
            frames(&mut h);
            assert_eq!(clicks.get(), 0, "{part}: out and back");

            let _ = h.mouse_down(at);
            let _ = h.mouse_move(Point::new(at.x + 12.0, at.y));
            press(&mut h, Key::Escape);
            let _ = h.mouse_up(at);
            frames(&mut h);
            assert_eq!(clicks.get(), 0, "{part}: cancelled with Escape");

            let _ = h.click_at(at);
            frames(&mut h);
            assert_eq!(clicks.get(), 1, "{part}: the next click counts");
        }
    });
}

#[test]
fn nothing_is_dragged_in_a_disabled_part_of_the_window() {
    on_main(|| {
        for disabled in [false, true] {
            let list = Signal::new(vec![1u32, 2, 3]);
            let before = list.peek();
            let bound = list.clone();
            let mut h = mount(move || {
                let rows = reorderable_column(
                    bound.clone(),
                    |n: &u32| *n,
                    |n: &u32| text(format!("Row {n}")),
                );
                Box::new(column().width(360.0).child(rows).disabled(disabled))
            });
            let at = centre_of(&h, "Row 1");
            h.drag(at, Point::new(at.x, at.y + 60.0), 8);
            frames(&mut h);
            assert_eq!(list.peek() == before, disabled, "disabled: {disabled}");
        }
    });
}

#[test]
fn nothing_is_dropped_into_a_disabled_part_of_the_window() {
    on_main(|| {
        for disabled in [false, true] {
            let drops = Rc::new(Cell::new(0));
            let count = drops.clone();
            let mut h = mount(move || {
                let count = count.clone();
                let card = container().width(100.0).height(60.0).body(text("Card"));
                let bin = container().width(100.0).height(60.0).body(text("Bin"));
                let bin = bin.drop_target(DropDecl::new(move |_: u32, _| {
                    count.set(count.get() + 1);
                }));
                Box::new(
                    row()
                        .child(card.drag_source(DragSourceDecl::new(|_| 7u32)))
                        .child(column().child(bin).disabled(disabled)),
                )
            });
            let (from, to) = (centre_of(&h, "Card"), centre_of(&h, "Bin"));
            h.drag(from, to, 5);
            frames(&mut h);
            assert_eq!(drops.get(), u32::from(!disabled), "disabled: {disabled}");
        }
    });
}

// ── The wheel ──────────────────────────────────────────────────────────────

fn wheel(h: &mut Harness, at: Point) {
    let _ = h.dispatch_event(&UiEvent::Scroll {
        pos: at,
        delta_x: 0.0,
        delta_y: 40.0,
        modifiers: Modifiers::NONE,
        phase: ScrollPhase::Moved,
    });
    frames(h);
}

/// Turn the wheel over every 12 pixels of the window.
fn wheel_everywhere(h: &mut Harness) {
    for x in 0..30 {
        for y in 0..4 {
            wheel(h, Point::new(6.0 + 12.0 * x as f32, 6.0 + 12.0 * y as f32));
        }
    }
}

#[test]
fn the_wheel_changes_no_value_in_a_disabled_part_of_the_window() {
    on_main(|| {
        let at = || DateTime::new(CalendarDate::from_ymd(2026, 5, 4), Time::from_hms(9, 30, 0));
        for disabled in [false, true] {
            let number = Signal::new(5i64);
            let bound = number.clone();
            let mut h = mount(move || {
                let field = number_field(bound.clone()).width(200.0);
                Box::new(column().child(field).disabled(disabled))
            });
            wheel(&mut h, Point::new(40.0, 14.0));
            assert_eq!(number.peek() == 5, disabled, "number: {disabled}");

            let time = Signal::new(Time::from_hms(9, 30, 0));
            let bound = time.clone();
            let mut h = mount(move || {
                Box::new(
                    column()
                        .child(time_picker(bound.clone()))
                        .disabled(disabled),
                )
            });
            wheel_everywhere(&mut h);
            let kept = time.peek() == Time::from_hms(9, 30, 0);
            assert_eq!(kept, disabled, "time: {disabled}");

            // Its time half stands in a disabled picker.
            let both = Signal::new(at());
            let bound = both.clone();
            let mut h = mount(move || Box::new(date_time_picker(bound.clone()).disabled(disabled)));
            wheel_everywhere(&mut h);
            assert_eq!(both.peek() == at(), disabled, "date and time: {disabled}");
        }
    });
}

#[test]
fn a_digit_after_the_wheel_begins_a_new_number() {
    on_main(|| {
        let time = Signal::new(Time::from_hms(9, 30, 0));
        let bound = time.clone();
        let mut h = mount(move || Box::new(time_picker(bound.clone())));
        press(&mut h, Key::Tab);
        let _ = h.press_key(Key::Character("1".into()));
        frames(&mut h);
        assert_eq!(time.peek().hour, 1, "control: the hour takes the digit");
        wheel(&mut h, Point::new(14.0, 14.0));
        let turned = time.peek().hour;
        assert_ne!(turned, 1, "control: the wheel turns the hour");
        let _ = h.press_key(Key::Character("2".into()));
        frames(&mut h);
        assert_eq!(time.peek().hour, 2);
    });
}

// ── Tabs ───────────────────────────────────────────────────────────────────

#[test]
fn a_press_that_began_beside_the_tabs_selects_none() {
    on_main(|| {
        let tab = Signal::new(1u32);
        let bound = tab.clone();
        let mut h = mount(move || {
            let panel = tab_panel(bound.clone()).tab(1u32, "One", text("First"));
            let panel = panel.tab(2, "Two", text("Second"));
            Box::new(panel.width(300.0).height(200.0))
        });
        let two = centre_of(&h, "Two");
        let beside = [centre_of(&h, "First"), Point::new(290.0, two.y)];
        for from in beside {
            let _ = h.mouse_down(from);
            let _ = h.mouse_move(two);
            let _ = h.mouse_up(two);
            frames(&mut h);
            assert_eq!(tab.peek(), 1, "from {from:?}");
        }
        let _ = h.click_at(two);
        frames(&mut h);
        assert_eq!(tab.peek(), 2, "a click selects it");
    });
}
