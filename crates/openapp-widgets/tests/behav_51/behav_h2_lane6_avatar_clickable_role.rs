//! A clickable avatar is announced as what it is to the reader: a button.
//!
//! Minting `Avatar::clicked()` makes the avatar interactive (it joins the Tab
//! ring and Space / Enter activate it), so its natural role is
//! `AxRole::Button` with the Click action; an avatar nobody listens to stays
//! `AxRole::Image`. Both observed on the actual published AccessKit node.

use openapp_geo::Size;
use openapp_signals::SignalScope;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::avatar;

use crate::common::on_main;

/// Mount `widget` as the window root and return its published AccessKit node.
fn published_root(widget: impl Widget + 'static) -> accesskit::Node {
    let app = WidgetApp::new_once(move || WidgetApp::root(widget));
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 400.0,
        height: 300.0,
    })
    .unpainted()
    .install(app);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let rt = h.app().runtime(h.window_id()).unwrap();
    let root = rt.root().unwrap();
    rt.publish_full_ax_tree()
        .into_accesskit()
        .nodes
        .into_iter()
        .find(|(id, _)| id.0 == root.raw().get())
        .expect("the avatar publishes its node")
        .1
}

#[test]
fn a_clickable_avatar_publishes_a_button_with_click() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let av = avatar("Jane Smith");
            let _sub = av.clicked().subscribe(|_| {});
            let node = published_root(av);
            assert_eq!(
                node.role(),
                accesskit::Role::Button,
                "an avatar with a live `clicked()` is operable: it must be announced as a \
                 button, not an image"
            );
            assert!(
                node.supports_action(accesskit::Action::Click),
                "a clickable avatar exposes the Click action"
            );
            assert_eq!(node.label(), Some("Jane Smith"), "still named by its name");
        });
    });
}

#[test]
fn an_inert_avatar_stays_an_image() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let node = published_root(avatar("Jane Smith"));
            assert_eq!(node.role(), accesskit::Role::Image);
            assert!(!node.supports_action(accesskit::Action::Click));
        });
    });
}
