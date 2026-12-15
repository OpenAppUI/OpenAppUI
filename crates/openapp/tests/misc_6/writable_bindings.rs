#![cfg(feature = "ui-testing")]
use openapp::{
    prelude::*,
    testing::{role, run, Ui},
};
use std::time::Duration;

fn size() -> Size {
    Size {
        width: 500.0,
        height: 300.0,
    }
}

#[test]
fn projected_search_edits_clear_and_ime_preserve_siblings() {
    run(|| {
        let model = Signal::new((String::new(), 7));
        let query = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        let app = WidgetApp::new(move || WidgetApp::root(search_field(query.clone()).width(300.0)));
        let mut ui = Ui::new(app, size());
        ui.click(role(AxRole::SearchField));
        ui.type_text("abc");
        assert_eq!(model.peek(), ("abc".into(), 7));
        model.update(|v| v.1 = 9);
        ui.compose("猫", Some((3, 3)));
        assert_eq!(model.peek().0, "abc");
        ui.commit("猫");
        assert_eq!(model.peek(), ("abc猫".into(), 9));
        ui.press(Key::Escape);
        assert_eq!(model.peek(), (String::new(), 9));
    });
}

#[test]
fn debounced_search_cannot_overwrite_external_replacement_with_stale_draft() {
    run(|| {
        let model = Signal::new((String::new(), 7));
        let query = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                search_field(query.clone())
                    .debounce(Duration::from_millis(100))
                    .width(300.0),
            )
        });
        let mut ui = Ui::new(app, size());
        ui.click(role(AxRole::SearchField));
        ui.type_text("draft");
        assert_eq!(model.peek().0, "");
        ui.advance(Duration::from_millis(50));
        model.set(("external".into(), 8));
        ui.settle();
        ui.advance(Duration::from_millis(200));
        assert_eq!(model.peek(), ("external".into(), 8));
        ui.press(Key::Escape);
        ui.type_text("next");
        ui.advance(Duration::from_millis(200));
        assert_eq!(model.peek(), ("next".into(), 8));
    });
}

#[test]
fn rejected_search_writes_remain_owned_by_the_source() {
    run(|| {
        let source = Signal::new("fixed".to_owned());
        let query = SignalBinding::with_writer(source.read_only(), |_| false);
        let app = WidgetApp::new(move || WidgetApp::root(search_field(query.clone()).width(300.0)));
        let mut ui = Ui::new(app, size());
        ui.click(role(AxRole::SearchField));
        ui.type_text("x");
        ui.press(Key::Escape);
        assert_eq!(source.peek(), "fixed");
        ui.expect(role(AxRole::SearchField)).text("fixed");
    });
}

#[test]
fn projected_popup_clones_share_one_host_and_dismiss_only_the_bound_field() {
    run(|| {
        let model = Signal::new((true, 7));
        let open = model.project(|v| v.0, |v, x| v.0 = x);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(popup_when(open.clone(), || button("First")))
                    .child(popup_when(open.clone(), || button("Duplicate"))),
            )
        });
        let mut ui = Ui::new(app, size());
        ui.expect(role(AxRole::Button).named("First")).exists();
        ui.expect(role(AxRole::Button).named("Duplicate")).absent();
        ui.press(Key::Escape);
        assert_eq!(model.peek(), (false, 7));
        ui.expect(role(AxRole::Button).named("First")).absent();
        model.set((true, 9));
        ui.settle();
        ui.expect(role(AxRole::Button).named("First")).exists();
        ui.press(Key::Escape);
        assert_eq!(model.peek(), (false, 9));
    });
}

#[test]
fn code_area_remaps_projected_decorations_on_programmatic_edits() {
    run(|| {
        let deco = Decoration::new(
            1..3,
            DecorationKind::Background(Color::rgb(200, 100, 100).into()),
        );
        let model = Signal::new((vec![deco], 7));
        let decorations = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        let area = code_area(GapBuffer::from("abcd")).decorations(decorations);
        let handle = area.handle();
        model.update(|v| v.1 = 9);
        handle.replace(0..0, "xy").unwrap();
        assert_eq!(model.peek().0[0].range, 3..5);
        assert_eq!(model.peek().1, 9);
    });
}

#[test]
fn projected_list_selection_is_written_by_keyboard_and_pruned_by_identity() {
    run(|| {
        let model = Signal::new((Selection::<u32>::default(), 7));
        let selection = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                list_view(VecModel::from(vec![10u32, 20u32, 30u32]), |value, _| {
                    text(value.to_string())
                })
                .selection(selection.clone(), |value| *value)
                .width(300.0)
                .height(200.0),
            )
        });
        let mut ui = Ui::new(app, size());
        ui.press(Key::Tab);
        ui.press(Key::ArrowDown);
        assert!(model.peek().0.contains(&10));
        model.update(|v| v.1 = 9);
        ui.press(Key::ArrowDown);
        assert!(model.peek().0.contains(&20));
        assert_eq!(model.peek().1, 9);
        let binding = model.project(|v| v.0.clone(), |v, x| v.0 = x);
        Selection::retain_present(&binding, |key: &u32| *key != 20);
        assert!(!model.peek().0.contains(&20));
        assert_eq!(model.peek().1, 9);
    });
}

#[test]
fn debounced_search_restores_owner_value_after_a_refused_write() {
    run(|| {
        let source = Signal::new("fixed".to_owned());
        let query = SignalBinding::with_writer(source.read_only(), |_| false);
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                search_field(query.clone())
                    .debounce(Duration::from_millis(100))
                    .width(300.0),
            )
        });
        let mut ui = Ui::new(app, size());
        ui.click(role(AxRole::SearchField));
        ui.type_text("x");
        ui.advance(Duration::from_millis(200));
        assert_eq!(source.peek(), "fixed");
        ui.expect(role(AxRole::SearchField)).text("fixed");
        ui.press(Key::Escape);
        ui.expect(role(AxRole::SearchField)).text("fixed");
    });
}
