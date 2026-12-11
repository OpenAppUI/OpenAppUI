//! Projected application values through real input, editor composition, and form descriptors.
use crate::common::on_main;
use openapp_geo::Size;
use openapp_platform::{Key, Modifiers};
use openapp_signals::{field, Signal};
use openapp_widget::{Accessible, Widget, WidgetApp};
use openapp_widgets::*;
use openapp_widgets_testkit::MountSpec;

#[derive(Clone, PartialEq)]
struct Model {
    name: String,
    enabled: bool,
    tri: TriState,
    level: f32,
    range: (f32, f32),
    choice: i32,
    optional: Option<f64>,
}
impl Default for Model {
    fn default() -> Self {
        Self {
            name: "initial".into(),
            enabled: false,
            tri: TriState::Indeterminate,
            level: 0.0,
            range: (0.2, 0.8),
            choice: 0,
            optional: None,
        }
    }
}

#[test]
fn bound_controls_write_the_latest_parent_without_clobbering_siblings() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let model = Signal::new(Model::default());
        let source = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                column()
                    .child(checkbox("Check", field!(source, enabled)))
                    .child(checkbox("Tri", field!(source, tri)))
                    .child(switch(field!(source, enabled)).label("Switch"))
                    .child(toggle_button("Toggle", field!(source, enabled)))
                    .child(
                        text_field_bound(field!(source, name))
                            .accessibility_label("Name")
                            .build(),
                    ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 500.0,
            height: 400.0,
        })
        .install(app);
        h.env().set_reduce_motion(true);
        h.ax_press("Tri").unwrap();
        assert_eq!(model.peek().tri, TriState::On);
        h.ax_press("Check").unwrap();
        assert!(model.peek().enabled);
        h.ax_press("Switch").unwrap();
        assert!(!model.peek().enabled);
        h.ax_press("Toggle").unwrap();
        assert!(model.peek().enabled);
        assert!(h.ax_focus("Name"));
        h.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
        h.type_str("edited");
        assert_eq!(model.peek().name, "edited");
        assert!(model.peek().enabled);
        model.update(|m| {
            m.name = "external".into();
            m.level = 0.5;
        });
        h.tick_until_idle();
        assert_eq!(
            h.ax_walk()
                .iter()
                .find(|hit| hit.announced_label.as_deref() == Some("Name"))
                .unwrap()
                .node
                .value
                .as_deref(),
            Some("external")
        );
        assert_eq!(model.peek().level, 0.5);
    });
}

#[test]
fn every_bound_editor_preserves_preedit_on_sibling_writes() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        for kind in 0..4 {
            let model = Signal::new(Model::default());
            let source = model.clone();
            type CompositionProbe = std::rc::Rc<std::cell::RefCell<Option<Box<dyn Fn() -> bool>>>>;
            let composition: CompositionProbe = Default::default();
            let observe = composition.clone();
            let app = WidgetApp::new(move || {
                let value = field!(source, name);
                macro_rules! build {
                    ($builder:expr) => {{
                        let builder = $builder.accessibility_label("Editor");
                        let handle = builder.handle();
                        *observe.borrow_mut() =
                            Some(Box::new(move || handle.composition_range().is_some()));
                        builder.build().into_boxed_widget()
                    }};
                }
                let editor: Box<dyn Widget> = match kind {
                    0 => build!(text_field_bound(value)),
                    1 => build!(text_area_bound(value)),
                    2 => build!(rich_text_field_bound(value)),
                    _ => build!(rich_text_area_bound(value)),
                };
                WidgetApp::root(column().child(editor))
            });
            let mut h = MountSpec::new(Size {
                width: 500.0,
                height: 300.0,
            })
            .install(app);
            assert!(h.ax_focus("Editor"));
            h.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
            h.compose("漢", Some((3, 3)));
            assert_eq!(
                model.peek().name,
                "initial",
                "preedit must stay out of the source"
            );
            assert!(composition.borrow().as_ref().unwrap()());
            model.update(|m| m.enabled = true);
            h.tick_until_idle();
            assert!(
                composition.borrow().as_ref().unwrap()(),
                "sibling writes must not cancel preedit"
            );
            // Escape cancels the still-live preedit; it must not have been committed by a sibling update.
            h.press_key(Key::Escape);
            h.tick_until_idle();
            assert_eq!(model.peek().name, "initial");
            assert!(model.peek().enabled);
            h.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
            h.type_str("confirmed");
            assert_eq!(model.peek().name, "confirmed");
            model.update(|m| m.level = 0.5);
            h.tick_until_idle();
            h.chord(Modifiers::ACCELERATOR, Key::Character("z".into()));
            assert_ne!(
                model.peek().name,
                "confirmed",
                "sibling writes must preserve native undo"
            );
            assert_eq!(model.peek().level, 0.5);
            h.compose("新", Some((3, 3)));
            assert!(composition.borrow().as_ref().unwrap()());
            model.update(|m| m.name = "replacement".into());
            h.tick_until_idle();
            assert!(
                !composition.borrow().as_ref().unwrap()(),
                "changed bound text cancels composition"
            );
            assert_eq!(model.peek().name, "replacement");
        }
    });
}

#[test]
fn value_control_roster_accepts_projections_and_preserves_optional_semantics() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let app = WidgetApp::new(move || {
            let model = Signal::new(Model::default());
            let slider = slider(field!(model, level)).range(0.0, 10.0).step(1.0);
            let dial = dial(field!(model, level)).range(0.0, 10.0).step(1.0);
            slider.step_by_for_test(1);
            dial.step_by_for_test(1);
            assert_eq!(model.peek().level, 2.0);
            let range = range_slider(field!(model, range));
            range.key_step_for_test(1);
            assert_eq!(model.peek().range.1, 0.8);
            let radio = radio_group(field!(model, choice))
                .option(0, "zero")
                .option(1, "one");
            radio.select_for_test(1);
            assert_eq!(model.peek().choice, 1);
            let segmented = segmented_control(field!(model, choice))
                .segment(0, "zero")
                .segment(1, "one");
            segmented.select_for_test(0);
            assert_eq!(model.peek().choice, 0);
            let _dropdown = dropdown(field!(model, choice)).option(0, "zero");
            let _tabs = tab_panel(field!(model, choice)).tab(0, "zero", text("body"));
            let _disclosure = disclosure_group("More", field!(model, enabled)).body(text("body"));
            let _combo = combobox::<String>(field!(model, name));
            let number = number_field(field!(model, optional)).min(0.0).max(10.0);
            number.set_text_for_test("3".into());
            number.commit_text_for_test();
            assert_eq!(model.peek().optional, Some(3.0));
            number.set_text_for_test("".into());
            number.commit_text_for_test();
            assert_eq!(model.peek().optional, None);
            assert_eq!(model.peek().name, "initial");
            let _fields = [
                FormFieldKind::text(field!(model, name)),
                FormFieldKind::password(field!(model, name)),
                FormFieldKind::toggle(field!(model, enabled)),
                FormFieldKind::select(field!(model, name), Signal::new(vec!["initial".into()])),
            ];
            WidgetApp::root(
                column()
                    .child(slider)
                    .child(dial)
                    .child(range)
                    .child(radio)
                    .child(segmented)
                    .child(_dropdown)
                    .child(_tabs)
                    .child(_disclosure)
                    .child(_combo)
                    .child(number)
                    .child(chip("Selected").value(field!(model, enabled)))
                    .child(font_picker(field!(model, name))),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 600.0,
            height: 900.0,
        })
        .capture(openapp_widgets_testkit::Capture::Unpainted)
        .install(app);
        h.env().set_reduce_motion(true);
        h.settle(std::time::Duration::from_millis(50), 20);
    });
}
