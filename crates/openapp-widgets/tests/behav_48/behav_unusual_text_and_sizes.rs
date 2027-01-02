//! **Widgets with text, numbers and settings that their samples do not show**:
//! a right-to-left window, long words, large system text that is turned on and
//! off, and values in a small range.
#![forbid(unsafe_code)]

use crate::common::{on_main, MountSpec};
use openapp_geo::{LayoutDirection, Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Event, Signal};
use openapp_style::AccessibilityPreferences;
use openapp_widget::{Accessible as _, AxRole, Sizable as _, Widget, WidgetApp};
use openapp_widgets::*;
use std::time::Duration;

type Window = HeadlessHarness<WidgetApp>;

const ARABIC: &str = "مرحبا بالعالم";
const GERMAN: &str = "Donaudampfschifffahrtsgesellschaftskapitänsmütze";
const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};

fn open<W: Widget + 'static>(
    direction: LayoutDirection,
    text_scale: f32,
    root: impl Fn() -> W + 'static,
) -> Window {
    openapp_text::install_default_text_model_registry_factory();
    let mut app = WidgetApp::new(move || WidgetApp::root(root()));
    app.set_layout_direction(app.primary_window(), direction);
    let mut h = MountSpec::new(WINDOW).unpainted().install(app);
    set_text_scale(&mut h, text_scale);
    h
}

fn set_text_scale(h: &mut Window, text_scale: f32) {
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = text_scale;
    h.env().set_accessibility_prefs(prefs);
    wait(h);
}

fn wait(h: &mut Window) {
    for _ in 0..20 {
        let _ = h.advance(Duration::from_millis(50));
    }
}

/// How many pixels of the window are text: far from the light ground.
fn dark_pixels(h: &mut Window) -> usize {
    let frame = h.snapshot();
    let dark = |px: &&[u8]| px[..3].iter().all(|c| *c < 110);
    frame.rgba().chunks_exact(4).filter(dark).count()
}

/// The box of the node that is announced as `name`.
fn box_of(h: &Window, role: AxRole, name: &str) -> Rect {
    let nodes = h.ax_walk();
    let found = nodes
        .iter()
        .find(|n| n.node.role == role && n.announced_label.as_deref() == Some(name));
    let all = || -> Vec<_> {
        let what = |n: &_| -> String { format!("{n:?}").chars().take(160).collect() };
        nodes.iter().map(what).collect()
    };
    let found = found.unwrap_or_else(|| panic!("no {role:?} {name:?} in {:#?}", all()));
    found.bounds.expect("the node has a place")
}

/// The same widget shows as much text in a right-to-left window as in a
/// left-to-right one, whatever the text is.
#[track_caller]
fn reads_the_same_in_both_directions<W: Widget + 'static>(
    what: &str,
    press: Option<Point>,
    root: impl Fn(&'static str) -> W + Copy + 'static,
) {
    for words in [ARABIC, GERMAN] {
        let shown = [LayoutDirection::Ltr, LayoutDirection::Rtl].map(|direction| {
            let mut h = open(direction, 1.0, move || root(words));
            if let Some(at) = press {
                let _ = h.click_at(at);
                wait(&mut h);
            }
            dark_pixels(&mut h)
        });
        let [left, right] = shown;
        assert!(left > 100, "{what}: {words} shows {left} dark pixels");
        assert!(
            right.abs_diff(left) * 6 < left,
            "{what}: {words} has {left} dark pixels left to right and {right} right to left"
        );
    }
}

fn picker(words: &'static str) -> impl Widget {
    let chosen = dropdown(Signal::new(0u8))
        .option(0u8, words)
        .option(1u8, words);
    column().child(chosen.width(180.0))
}

#[test]
fn a_dropdown_shows_its_choice_in_a_right_to_left_window() {
    on_main(|| reads_the_same_in_both_directions("dropdown", None, picker));
}

#[test]
fn an_open_dropdown_shows_its_list_in_a_right_to_left_window() {
    // The middle of the window is in the control in both directions.
    let whole = |words: &'static str| {
        dropdown(Signal::new(1u8))
            .option(0u8, words)
            .option(1u8, "B")
    };
    let at = Point::new(200.0, 12.0);
    on_main(move || {
        reads_the_same_in_both_directions("list", Some(at), move |w| column().child(whole(w)))
    });
}

#[test]
fn a_wizard_shows_its_title_in_a_right_to_left_window() {
    on_main(|| {
        reads_the_same_in_both_directions("wizard", None, |words| {
            let page = WizardPage::new(words, text("·"));
            column().child(wizard(Signal::new(0usize)).page(page).width(300.0))
        });
    });
}

#[test]
fn a_menu_button_is_as_high_as_its_large_text_and_opens_at_its_lower_edge() {
    on_main(|| {
        let copy = || MenuItem::item("Copy link", None, "share.copy", Event::new());
        let menu = move || MenuDef::new("Share", vec![copy()]);
        let button = move || column().child(menu_button(menu()).width(200.0));
        let mut h = open(LayoutDirection::Ltr, 3.0, button);
        let place = box_of(&h, AxRole::Button, "Share");
        assert!(place.size.height >= 50.0, "3x text in {place:?}");
        let _ = h.click_at(Point::new(40.0, place.origin.y + place.size.height - 4.0));
        wait(&mut h);
        let open = h.ax_walk().iter().any(|n| n.node.role == AxRole::MenuItem);
        assert!(open, "a press at the lower edge opens the menu");
    });
}

#[test]
fn a_toolbar_has_the_items_that_fit_after_the_text_size_changes() {
    on_main(|| {
        let bar = || {
            let names = ["Open", "Save", "Share", "Print", "Export"];
            let bar = names
                .into_iter()
                .fold(toolbar(), |bar, name| bar.child(button(name)));
            column().child(bar)
        };
        let buttons = |h: &Window| {
            let nodes = h.ax_walk().into_iter();
            let buttons = nodes.filter(|n| n.node.role == AxRole::Button);
            buttons
                .map(|n| format!("{:?} {:?}", n.announced_label, n.bounds))
                .collect::<Vec<_>>()
        };
        for (before, after) in [(3.0, 1.0), (3.0, 1.5), (1.5, 2.5), (1.0, 3.0), (1.5, 1.3)] {
            let fresh = buttons(&open(LayoutDirection::Ltr, after, bar));
            let mut h = open(LayoutDirection::Ltr, before, bar);
            set_text_scale(&mut h, after);
            assert_eq!(buttons(&h), fresh, "text at {before}x, then at {after}x");
        }
    });
}

/// What the control of `role` says its value is.
fn spoken(h: &Window, role: AxRole) -> Vec<String> {
    let nodes = h.ax_walk();
    let of_role = nodes.iter().filter(|n| n.node.role == role);
    of_role
        .filter_map(|n| n.node.value.clone().map(|v| v.to_string()))
        .collect()
}

#[test]
fn a_value_in_a_small_range_reads_with_the_digits_it_needs() {
    on_main(|| {
        let h = open(LayoutDirection::Ltr, 1.0, || {
            column()
                .child(slider(Signal::new(0.0035)).range(0.0, 0.01))
                .child(slider(Signal::new(0.125)).range(0.0, 1.0).step(0.125))
                .child(slider(Signal::new(0.35)))
                .child(range_slider(Signal::new((0.0025, 0.0075))).range(0.0, 0.01))
                .child(dial(Signal::new(0.0035)).range(0.0, 0.01))
        });
        let said = spoken(&h, AxRole::Slider).join("\n");
        for (want, of) in [
            ("0.0035 (min 0, max 0.01)", 2),
            ("0.125 (min 0, max 1)", 1),
            ("0.35 (min 0, max 1)", 1),
            ("0.0025", 1),
            ("0.0075", 1),
        ] {
            assert!(said.matches(want).count() >= of, "{want} in:\n{said}");
        }
    });
}

#[test]
fn a_slider_with_its_value_is_as_high_as_large_text() {
    on_main(|| {
        let h = open(LayoutDirection::Ltr, 2.0, || {
            column().child(
                slider(Signal::new(0.5))
                    .show_value(true)
                    .accessibility_label("Gain"),
            )
        });
        let height = box_of(&h, AxRole::Slider, "Gain").size.height;
        assert!(height >= 28.0, "2x text in a {height} px row");
    });
}

#[test]
fn the_search_field_of_a_command_palette_is_as_high_as_large_text() {
    on_main(|| {
        let h = open(LayoutDirection::Ltr, 2.0, || {
            let items = Signal::new(vec!["Close".to_string()]);
            column().child(command_palette(Signal::new(true)).items(items))
        });
        let height = box_of(&h, AxRole::TextField, "Search commands").size.height;
        assert!(height >= 44.0, "2x text in a {height} px field");
    });
}

#[test]
fn a_calendar_of_its_own_size_keeps_its_days_apart_with_large_text() {
    on_main(|| {
        let day = CalendarDate::from_ymd(2026, 9, 20);
        let calendar = move || row().child(calendar_view(Signal::new(day)));
        let width = |scale| {
            let h = open(LayoutDirection::Ltr, scale, calendar);
            box_of(&h, AxRole::ListBoxOption, "Sunday, September 20, 2026")
                .size
                .width
        };
        let (normal, large) = (width(1.0), width(2.0));
        assert!(
            large >= normal * 1.4,
            "a day is {normal} px wide, and {large} px with 2x text"
        );
    });
}

#[test]
fn a_long_label_leaves_the_cancel_button_of_a_confirmation_in_the_dialog() {
    on_main(|| {
        let h = open(LayoutDirection::Ltr, 2.0, || {
            let ask = confirm(Signal::new(true), "Delete?").message("This cannot be undone.");
            column().child(text("x")).child(ask.confirm_label(GERMAN))
        });
        let dialog = h.ax_walk();
        let dialog = dialog.iter().find(|n| {
            matches!(
                n.node.role,
                AxRole::Alert | AxRole::Dialog | AxRole::AlertDialog
            )
        });
        let dialog = dialog.and_then(|n| n.bounds).expect("a dialog");
        for name in ["Cancel", GERMAN] {
            let b = box_of(&h, AxRole::Button, name);
            assert!(
                b.origin.x >= dialog.origin.x
                    && b.origin.x + b.size.width <= dialog.origin.x + dialog.size.width,
                "{name} at {b:?} in {dialog:?}"
            );
        }
    });
}

/// The buttons under a dialog and a wizard have room for large text.
#[test]
fn the_buttons_of_dialogs_and_wizards_are_as_high_as_large_text() {
    on_main(|| {
        let ask = || column().child(confirm(Signal::new(true), "Delete?").confirm_label("Yes"));
        let pages = || {
            let page = |name| WizardPage::new(name, text(name));
            let steps = wizard(Signal::new(0usize))
                .page(page("One"))
                .page(page("Two"));
            column().child(steps)
        };
        let about = || column().child(about_dialog(Signal::new(true)).app_name("Notes"));
        let dialog = open(LayoutDirection::Ltr, 2.0, ask);
        let wizard = open(LayoutDirection::Ltr, 2.0, pages);
        let about = open(LayoutDirection::Ltr, 2.0, about);
        for (h, name) in [(&dialog, "Yes"), (&wizard, "Next"), (&about, "OK")] {
            let height = box_of(h, AxRole::Button, name).size.height;
            assert!(height >= 40.0, "{name}: 2x text in a {height} px button");
        }
    });
}

#[test]
fn a_long_column_title_of_a_board_stays_in_its_column() {
    on_main(|| {
        // The pixels of the second column's title, beside a first column of this name.
        let second = |first: &'static str| {
            let lane = |id, name: &str| KanbanColumn::new(KanbanColumnId::new(id), name);
            let lanes = vec![lane(1, first), lane(2, "Doing")];
            let board = Signal::new(KanbanDocument::new(lanes, vec![]));
            let mut h = open(LayoutDirection::Ltr, 1.0, move || {
                let board = KanbanBoard::new(board.clone()).expect("a board");
                column().child(board.height(260.0))
            });
            let frame = h.snapshot();
            let row = frame.width() as usize * 4;
            let past = |line: &[u8]| line[290 * 4..].to_vec();
            frame
                .rgba()
                .chunks_exact(row)
                .take(70)
                .flat_map(past)
                .collect::<Vec<_>>()
        };
        let same = second("To do") == second(GERMAN);
        assert!(same, "the long title is drawn over the next one");
    });
}

#[test]
fn a_seven_segment_display_shows_the_decimal_point() {
    on_main(|| {
        let shown = |digits: &'static str| {
            let root = move || column().child(lcd_display(digits));
            dark_pixels(&mut open(LayoutDirection::Ltr, 1.0, root))
        };
        assert!(shown("1.5") > shown("1 5"), "1.5 reads as 1 5");
        assert!(shown("1,5") > shown("1 5"), "1,5 reads as 1 5");
    });
}

#[test]
fn the_border_of_a_menu_button_is_inside_its_box() {
    on_main(|| {
        let menu = || MenuDef::new("Share", vec![]);
        let root = move || column().child(row().child(menu_button(menu()).width(200.0)));
        let mut h = open(LayoutDirection::Ltr, 1.0, root);
        let place = box_of(&h, AxRole::Button, "Share");
        let right = (place.origin.x + place.size.width) as u32;
        let middle = (place.origin.y + place.size.height * 0.5) as u32;
        let frame = h.snapshot();
        let ground = frame.pixel(right + 20, middle);
        assert_eq!(frame.pixel(right, middle), ground, "the pixel past it");
        assert_ne!(frame.pixel(right - 1, middle), ground, "its last pixel");
    });
}
