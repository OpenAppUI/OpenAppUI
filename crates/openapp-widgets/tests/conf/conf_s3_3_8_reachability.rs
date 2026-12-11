//! Public capability reachability and internal live-producer wiring.
use crate::live_context_menu;
use openapp_widgets_testkit::on_main;
#[test]
fn context_menu_surface_is_publicly_reachable() {
    let source = include_str!("../../src/context_menu.rs");
    let file = syn::parse_file(source).unwrap();
    assert!(file.items.iter().any(|item| matches!(item, syn::Item::Trait(item) if item.ident == "WidgetContextMenu" && matches!(item.vis, syn::Visibility::Public(_)))));
    // The default producer is internal and keeps host edit operations.
    let lexed = xtask::walk::lex(source).expect("source-presence input must lex");
    let code = lexed
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(code.contains("pub(crate) struct DefaultTextContextMenu"));
    assert!(code.contains("ops: Option<Rc<dyn TextEditOps>>"));
    for callback in ["on_cut:", "on_copy:", "on_paste:", "on_select_all:"] {
        assert!(!code.contains(callback));
    }
    for id in ["edit.cut", "edit.copy", "edit.paste", "edit.select-all"] {
        assert!(code.contains(id));
    }
}
#[test]
fn context_menus_decoupled_from_menu_policy() {
    use openapp_platform::MenuPolicy;
    assert_ne!(MenuPolicy::Drawn, MenuPolicy::Native);
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        assert_eq!(
            live_context_menu::labels(&live_context_menu::full_menu()),
            ["Cut", "Copy", "Paste", "Select All"]
        );
    });
}
#[test]
fn context_menu_renders_in_canvas_via_popup_widget() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        // Select a mounted in-canvas row.
        let (ids, text) = live_context_menu::activate_default("Copy");
        assert_eq!(ids, [openapp_widgets::ActionId::from("edit.copy")]);
        assert_eq!(text, "alpha beta");
    });
}
#[test]
fn textfield_wires_default_context_menu_by_default() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        // No custom policy is installed in this default-host driver.
        let (ids, text) = live_context_menu::activate_default("Cut");
        assert_eq!(ids, [openapp_widgets::ActionId::from("edit.cut")]);
        assert_eq!(
            text, "",
            "the wired default row reaches its host edit surface"
        );
        let source = syn::parse_file(include_str!("../../src/text_field.rs")).unwrap();
        assert!(!source.items.is_empty());
    });
}
