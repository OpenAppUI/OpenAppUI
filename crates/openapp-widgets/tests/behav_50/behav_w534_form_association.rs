//! W5-34: association, live names, label focus and real two-column spacing.
#![forbid(unsafe_code)]
use openapp_geo::{Point, Size};
use openapp_platform::query::Query;
use openapp_signals::Signal;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{form, text_field};
use openapp_widgets_testkit::{on_main, MountSpec};
fn mount(label: Signal<String>) -> openapp_platform::headless::HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        WidgetApp::root(form().width(420.0).row(
            label.clone(),
            text_field(EditHistory::new(openapp_text::GapBuffer::new())).build(),
        ))
    });
    let mut h = MountSpec::new(Size {
        width: 440.0,
        height: 180.0,
    })
    .install(app);
    h.tick_until_idle();
    h
}
#[test]
fn form_publishes_a_real_label_relation() {
    on_main(|| {
        let h = mount(Signal::new("Email".to_owned()));
        let field = h.find(Query::type_name("TextField"));
        assert_eq!(field.len(), 1);
        let label = h
            .find(Query::label("Email"))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Paragraph)
            .expect("visible label");
        let runtime = h.app().runtime(h.window_id()).unwrap();
        assert_eq!(
            runtime.arena().resolved_labelled_by(field[0].owner),
            label.widget_id(),
            "Form must associate the visible label with the actual field"
        );
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let node = update
            .nodes
            .iter()
            .find(|(id, _)| id.0 == field[0].owner.raw().get())
            .unwrap();
        assert_eq!(
            node.1.labelled_by(),
            &[accesskit::NodeId(label.widget_id().unwrap().raw().get())]
        );
    });
}
#[test]
fn form_label_renames_the_field_without_copying_its_name() {
    on_main(|| {
        let label = Signal::new("Email".to_owned());
        let mut h = mount(label.clone());
        let id = h.find(Query::type_name("TextField"))[0].owner;
        label.set("Adresse".to_owned());
        h.tick_until_idle();
        let renamed = h.find(Query::label("Adresse")).into_ax();
        assert!(
            renamed.iter().any(|hit| hit.widget_id() == Some(id)),
            "a label relation must announce the live label on the same field"
        );
        assert!(h.find(Query::label("Email")).is_empty());
    });
}
#[test]
fn form_label_click_focuses_its_field() {
    on_main(|| {
        let mut h = mount(Signal::new("Email".to_owned()));
        let id = h.find(Query::type_name("TextField"))[0].owner;
        let label = h
            .find(Query::label("Email"))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Paragraph)
            .unwrap();
        let rect = label.bounds.unwrap();
        assert!(rect.size.width > 0.0 && rect.size.height > 0.0);
        h.click_at(Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        ));
        assert_eq!(
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .focus()
                .focused()
                .map(|w| w.id()),
            Some(id)
        );
    });
}
#[test]
fn form_default_gap_separates_the_label_and_field() {
    on_main(|| {
        let mut h = mount(Signal::new("Email".to_owned()));
        let label = h
            .find(Query::label("Email"))
            .into_ax()
            .into_iter()
            .find(|hit| hit.node.role == openapp_a11y::AxRole::Paragraph)
            .unwrap()
            .bounds
            .unwrap();
        let runtime = h.app().runtime(h.window_id()).unwrap();
        let field_id = h.find(Query::type_name("TextField"))[0].owner;
        let field = runtime.bounds_for_test_support().get(field_id).unwrap();
        let gap = field.origin.x - (label.origin.x + label.size.width);
        assert!(
            gap >= openapp_style::SpacingScale::baseline().sm - 0.01,
            "Form's token gap must separate the columns, got {gap}"
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/style-axes-evidence/codex-batch8/w5-34/frames/default");
        openapp_widgets_testkit::dump::dump_with_traces(&mut h, &root, None)
            .expect("native Form evidence");
    });
}

#[test]
fn help_is_a_live_description_and_plain_rows_stay_without_help() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let help = Signal::new("We will send a receipt".to_owned());
        let help_build = help.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                form()
                    .width(420.0)
                    .row_with_help(
                        "Email",
                        help_build.clone(),
                        text_field(EditHistory::new(openapp_text::GapBuffer::new())).build(),
                    )
                    .row(
                        "Name",
                        text_field(EditHistory::new(openapp_text::GapBuffer::new())).build(),
                    ),
            )
        });
        let mut h = MountSpec::new(Size {
            width: 440.0,
            height: 240.0,
        })
        .install(app);
        h.tick_until_idle();
        let fields = h.find(Query::type_name("TextField"));
        assert_eq!(fields.len(), 2);
        let described = fields[0].owner;
        let hint = h
            .find(Query::label("We will send a receipt"))
            .unique_ax()
            .unwrap()
            .widget_id()
            .unwrap();
        let runtime = h.app().runtime(h.window_id()).unwrap();
        assert_eq!(
            runtime.arena().accessibility_described_by_of(described),
            Some(hint)
        );
        assert_eq!(
            runtime
                .arena()
                .accessibility_described_by_of(fields[1].owner),
            None
        );
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let node = update
            .nodes
            .iter()
            .find(|(id, _)| id.0 == described.raw().get())
            .unwrap();
        assert_eq!(
            node.1.described_by(),
            &[accesskit::NodeId(hint.raw().get())]
        );
        help.set("Receipt only; no marketing".to_owned());
        h.tick_until_idle();
        assert_eq!(
            h.find(Query::label("Receipt only; no marketing"))
                .unique_ax()
                .unwrap()
                .widget_id(),
            Some(hint)
        );
        assert_eq!(
            h.app()
                .runtime(h.window_id())
                .unwrap()
                .arena()
                .accessibility_described_by_of(described),
            Some(hint)
        );
    });
}

#[test]
fn the_inner_grid_uses_the_forms_offered_width() {
    on_main(|| {
        let h = mount(Signal::new("Email".to_owned()));
        let form = h.find(Query::type_name("Form"))[0].owner;
        let runtime = h.app().runtime(h.window_id()).unwrap();
        let arena = runtime.arena();
        let mut kids = Vec::new();
        arena.structural_children(form, &mut kids);
        assert_eq!(kids.len(), 1);
        let bounds = runtime.bounds_for_test_support();
        let outer = bounds.get(form).unwrap();
        let grid = bounds.get(kids[0]).unwrap();
        assert_eq!(
            grid.size.width, outer.size.width,
            "Form must offer its actual width to the shared grid track"
        );
    });
}
