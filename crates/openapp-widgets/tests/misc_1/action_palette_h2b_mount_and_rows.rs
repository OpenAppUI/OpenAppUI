//! The action palette mounts anywhere and lists only the app's actions.
//!
//! - The palette opens in the window's popup layer: mounted as the FIRST
//!   child of the window's tree, before a full-window sibling, it opens,
//!   takes the focus and receives the typed query (no mounting order).
//! - A `shortcut_palette(..)` binding is the framework's own toggle: it is no
//!   row of an `action_palette` projection, and its chord still toggles.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::{input_recipe, Key, Modifiers, Shortcut};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{Sizable as _, WidgetApp};
use openapp_widgets::action_palette::{action_palette, action_palette_items_keyed};
use openapp_widgets::{button, column, shortcut_palette, CommandPalette};

use crate::common::on_main;

const WIN: Size = Size {
    width: 640.0,
    height: 400.0,
};

fn reset_actions() {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(
        registry,
        openapp_platform_services::__test_resets(),
    )
    .expect("register reset owners");
    registry
        .reset_selected(&["openapp_platform_services::commands::actions"])
        .expect("reset the action registry");
}

/// Mounted first, before a full-window sibling, the palette still opens in
/// the popup layer and its search field takes the typed query.
#[test]
fn an_action_palette_mounted_first_opens_and_takes_the_query() {
    on_main(|| {
        reset_actions();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();
        let visible = Signal::new(false);
        let query: std::rc::Rc<std::cell::RefCell<Option<openapp_signals::ReadSignal<String>>>> =
            Default::default();
        let (v, q) = (visible.clone(), std::rc::Rc::clone(&query));
        let app = WidgetApp::new_once(move || {
            let palette = action_palette(v);
            *q.borrow_mut() = Some(palette.query_signal());
            WidgetApp::root(
                column()
                    .child(palette)
                    .child(button("Behind").width(WIN.width).height(WIN.height)),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..2 {
            let _ = h.tick();
        }
        visible.set(true);
        for _ in 0..3 {
            let _ = h.tick();
        }
        let _ = h.dispatch_event(&input_recipe::TextInput::new("abc".into()).build());
        for _ in 0..2 {
            let _ = h.tick();
        }
        let query = query.borrow().clone().expect("the palette was built");
        assert_eq!(
            query.peek(),
            "abc",
            "a palette mounted before a full-window sibling still opens on top and \
             takes the typed query"
        );
    });
}

/// The toggle a `shortcut_palette` binding registers is no row of the action
/// palette; its chord still toggles the bound palette.
#[test]
fn a_shortcut_palette_binding_is_no_action_palette_row() {
    on_main(|| {
        reset_actions();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::caret::install_default_text_model_registry_factory();
        let toggled = Signal::new(false);
        let bound = toggled.clone();
        let chord = Shortcut::new(Modifiers::ACCELERATOR, Key::Character("j".into()));
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(shortcut_palette(
                chord,
                CommandPalette::<String>::new(bound).items(Signal::new(vec!["Open".to_owned()])),
            ))
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..2 {
            let _ = h.tick();
        }

        let rows = action_palette_items_keyed(Signal::new(true));
        SignalRuntime::flush();
        let toggles: Vec<String> = rows
            .peek()
            .iter()
            .filter(|e| {
                e.identity
                    .to_string()
                    .starts_with("openapp.shortcut_palette.")
            })
            .map(|e| e.title.clone())
            .collect();
        assert!(
            toggles.is_empty(),
            "the action palette lists the framework's own palette toggle as a row: \
             {toggles:?}"
        );

        let platform = openapp_geo::Platform::current();
        let _ = h.dispatch_event(
            &input_recipe::KeyDown {
                key: Key::Character("j".into()),
                modifiers: Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(platform),
                repeat: false,
            }
            .build(),
        );
        for _ in 0..2 {
            let _ = h.tick();
        }
        assert!(
            toggled.peek(),
            "the binding's chord still opens its palette"
        );
    });
}

/// An app item that is no `Display` type.
#[derive(Clone)]
struct Note {
    title: &'static str,
}

/// `CommandPalette::with_label` builds a palette over an item type without
/// `Display`: the label is the default matcher's text.
#[test]
fn a_palette_over_an_item_type_without_display_matches_its_label() {
    on_main(|| {
        let palette =
            CommandPalette::with_label(Signal::new(true), |note: &Note| note.title.to_owned())
                .items(Signal::new(vec![
                    Note { title: "Alpha" },
                    Note { title: "Beta" },
                    Note { title: "Gamma" },
                ]));
        palette.set_query_for_test("bet".to_owned());
        assert_eq!(
            palette.filtered_for_test(),
            vec![1],
            "the label function is the text the default matcher scores"
        );
    });
}
