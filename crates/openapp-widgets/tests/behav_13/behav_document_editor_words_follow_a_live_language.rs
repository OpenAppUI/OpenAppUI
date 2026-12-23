//! A live language switch reaches every built-in word of the document editors.
//!
//! The oracle is the widget itself: after a switch from English to French, a
//! mounted editor must read exactly as one that was built in French. A label
//! taken from the catalog as a plain `String` at build time stays English and
//! shows up as a difference.

#![forbid(unsafe_code)]

use crate::canvas_editor_fixtures as fixtures;
use crate::common::on_main;
use openapp_geo::{Locale, Size};
use openapp_model::CellKind;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{
    column, filter_builder, property_inspector, FilterField, FilterGroup, FilterLogic, FilterNode,
    FilterNodeId, FilterOperator, FilterRule, Property,
};

type Build = fn() -> Box<dyn Widget>;

fn settle(h: &mut HeadlessHarness<WidgetApp>) {
    for _ in 0..40 {
        let _ = h.tick();
    }
}

/// Every word the window publishes, in tree order.
fn words(h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
    h.ax_walk()
        .into_iter()
        .flat_map(|hit| {
            [
                hit.announced_label.clone(),
                hit.node.name.clone(),
                hit.node.value.clone(),
                hit.node.state.placeholder.clone(),
            ]
        })
        .flatten()
        .filter(|word| !word.is_empty())
        .collect()
}

/// Mount `build` in `locale`, switch to each of `then`, and read the window.
fn read(build: Build, locale: Locale, then: Option<Locale>) -> Vec<String> {
    let scope = SignalScope::new();
    let read = scope.run(|| {
        let service = openapp_i18n::install_locale_service(locale);
        let app = WidgetApp::new_once(move || WidgetApp::root(column().fill().child(build())));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 1400.0,
            height: 1000.0,
        })
        .unpainted()
        .install(app);
        settle(&mut h);
        if let Some(locale) = then {
            service.set_locale(locale);
            settle(&mut h);
        }
        words(&h)
    });
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
        .expect("register locale owner");
    registry
        .reset_selected(&["openapp_i18n::locale_service::signals"])
        .expect("reset locale after teardown");
    read
}

/// Fail when a switch leaves `build` different from a build in the new language.
fn assert_follows(name: &'static str, build: Build) {
    on_main(move || {
        openapp_text::install_default_text_model_registry_factory();
        let french = Locale::FR;
        let english = read(build, Locale::EN_US, None);
        let built = read(build, french.clone(), None);
        assert_ne!(english, built, "{name}: the French words differ");
        let switched = read(build, Locale::EN_US, Some(french));
        let kept: Vec<_> = switched
            .iter()
            .filter(|word| !built.contains(word))
            .collect();
        assert!(kept.is_empty(), "{name} kept old words: {kept:?}");
        assert_eq!(switched, built, "{name}");
    });
}

fn filter() -> Box<dyn Widget> {
    let rule = |id, operator, operands| {
        FilterNode::Rule(FilterRule::new(
            FilterNodeId::new(id),
            "name",
            operator,
            operands,
        ))
    };
    let inner = FilterGroup::new(FilterNodeId::new(2), FilterLogic::Or).children(vec![rule(
        3,
        FilterOperator::Contains,
        vec!["a".into()],
    )]);
    let root = FilterGroup::new(FilterNodeId::new(1), FilterLogic::And).children(vec![
        FilterNode::Group(inner),
        rule(4, FilterOperator::In, vec!["a".into(), "b".into()]),
        rule(5, FilterOperator::Equals, vec!["b".into()]),
    ]);
    Box::new(
        filter_builder(
            Signal::new(root),
            vec![FilterField::new("name", "Name", CellKind::Text)],
        )
        .unwrap()
        .build(),
    )
}

fn inspector() -> Box<dyn Widget> {
    let size = Property::bound("size", "Size", Signal::new(3.0f64)).reset_with(|| Ok(()));
    Box::new(
        property_inspector()
            .property_session(size, |p| p.number())
            .unwrap()
            .build(),
    )
}

macro_rules! follows {
    ($($test:ident: $build:expr;)*) => {
        $(#[test]
        fn $test() {
            assert_follows(stringify!($test), $build);
        })*
    };
}

follows! {
    filter_builder_words: filter;
    property_inspector_words: inspector;
    token_field_words: || Box::new(fixtures::tokens());
    node_graph_words: || Box::new(fixtures::graph());
    timeline_words: || Box::new(fixtures::timeline());
    print_preview_words: || Box::new(fixtures::preview());
    kanban_words: || Box::new(fixtures::board());
    scheduler_words: || Box::new(fixtures::scheduler());
    pivot_words: || Box::new(fixtures::pivot());
    diff_words: || Box::new(fixtures::diff());
    paging_words: || Box::new(fixtures::paging());
    scene_toolbar_words: || {
        let scene = openapp_widgets::image(openapp_paint::ImageSource::Bytes(
            openapp_paint::test_support::fixtures::sample_png_bytes(40, 20, [220, 30, 70, 255])
                .into(),
        ))
        .into_scene();
        let toolbar = openapp_widgets::scene_toolbar(scene.view_handle());
        Box::new(column().fill().child(toolbar).child(scene))
    };
}
