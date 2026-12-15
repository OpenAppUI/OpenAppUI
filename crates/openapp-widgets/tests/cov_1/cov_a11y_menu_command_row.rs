//! **a11y coverage (Wave 3) — `MenuRow`'s `MenuItem::Command` name resolution.**
//!
//! `MenuRow::accessibility()` (menu_widget.rs:1394) resolves each row's name
//! per its `MenuItem` variant. The `Command(ActionId)` arm (menu_widget.rs:
//! 1422-1431) is the DARK one: it looks the id up in the
//! `openapp_platform_services` action registry, using the registered
//! `ActionDef::title` when present and the `⟨id⟩` fallback label when the id is
//! unregistered (late-binding — the row renders disabled until the action
//! exists). This pins BOTH sub-arms through the REAL publish path: a `Menu`
//! carrying a `MenuItem::command(..)` row, mounted in a runtime, surfaces a
//! `MenuItem`-role node whose label is the registered title, and a row bound to
//! an UNREGISTERED id surfaces the `⟨id⟩` placeholder.
//!
//! Band-aid-immune: asserts the translated `accesskit::Node.label()` in the
//! assembled `publish_full_ax_tree()` update. AP#18: reverting the
//! `Some(def) => def.title.clone()` arm to the `⟨id⟩` fallback REDs the
//! registered-title assertion.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_platform_services::{register_action, unregister_action, ActionDef, MenuItem};
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::Menu;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const SURFACE: Size = Size {
    width: 320.0,
    height: 400.0,
};

/// Labels of every published `MenuItem`-role node, in tree order.
fn menu_item_labels(update: &accesskit::TreeUpdate) -> Vec<String> {
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == accesskit::Role::MenuItem)
        .filter_map(|(_, n)| n.label().map(str::to_string))
        .collect()
}

fn publish_menu(win: u64, build: impl FnOnce() -> Menu) -> accesskit::TreeUpdate {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
    let menu = runtime.scope_run(build);
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(menu));
    runtime.set_root(id);
    let mut painter = MockPainter::new();
    runtime.tick(&[], SURFACE, &mut painter);
    runtime.layout(SURFACE);
    runtime.paint(&mut painter as &mut dyn Painter);
    runtime.publish_full_ax_tree().into_accesskit()
}

#[test]
fn command_row_reads_the_registered_action_title() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            // Register the action BEFORE publish — the row resolves its title
            // at publish time via `platform_services::action(id)`.
            register_action(ActionDef::new("cov.newnote", "New Note"));
            let update = publish_menu(0xC0_30, || {
                Menu::new(vec![MenuItem::command("cov.newnote")])
            });
            let labels = menu_item_labels(&update);
            assert!(
                labels.iter().any(|l| l == "New Note"),
                "a Command row must announce the REGISTERED action's title; got {labels:?}"
            );
            unregister_action(&"cov.newnote".into());
        });
    });
}

/// An unregistered id late-binds: the row announces the `⟨id⟩` placeholder
/// rather than vanishing (mirrors the disabled-until-registered render).
#[test]
fn unregistered_command_row_reads_the_bracketed_id_fallback() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        SignalScope::new().run(|| {
            // Ensure the id is NOT registered.
            unregister_action(&"cov.ghost".into());
            let update = publish_menu(0xC0_31, || Menu::new(vec![MenuItem::command("cov.ghost")]));
            let labels = menu_item_labels(&update);
            assert!(
                labels.iter().any(|l| l == "⟨cov.ghost⟩"),
                "an unregistered Command id must announce the ⟨id⟩ placeholder; got {labels:?}"
            );
        });
    });
}
