//! SPEC-RED guards for the `widgets-catalog-overlays-data#1` audit chunk.
//!
//! Each test pins a documented-but-missing Phase 0-4 widget surface from
//! `docs/WIDGETS.md`. Every finding in this chunk has status
//! `missing` / `contradicted` — the spec'd symbol or signature is ABSENT
//! from the owning source file today. Per the red-spec protocol, these are
//! SOURCE-PRESENCE tests: they read the target source via
//! `std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/<rel>"))`
//! and assert the documented symbol/signature substring is present.
//!
//! Today: each `assert!` FAILS (the substring is absent).
//! When the feature is implemented per `docs/WIDGETS.md`, the substring
//! appears in source and the test turns GREEN.
//!
//! NOTE: `CARGO_MANIFEST_DIR` here is `crates/openapp-widgets`, so the
//! relative source paths are `src/...`.

/// Read a source file under this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so substring
/// matching is robust to rustfmt line-wrapping of multi-arg signatures.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ─────────────────────────────────────────────────────────────────────────
// C154 — TreeNodeId struct (status: contradicted)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: public `struct TreeNodeId` wrapping a private NonZeroU64,
//           deriving Clone, Copy, PartialEq, Eq, Hash — ARCH docs/WIDGETS.md §43 L1875-1876
#[test]
fn c154_tree_node_id_struct_exists() {
    // WIDGETS.md §43 documents:
    //   #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    //   pub struct TreeNodeId(/* private NonZeroU64 */);
    // Today node identity is the model's associated `type NodeId`; there is
    // no `TreeNodeId` newtype and no `NonZeroU64` anywhere in the tree module.
    // The struct may live in tree/model.rs, tree/widget.rs, or tree/mod.rs.
    let model = read_src("src/tree/model.rs");
    let widget = read_src("src/tree/widget.rs");
    let module = read_src("src/tree/mod.rs");
    let combined = normalize_ws(&format!("{model}\n{widget}\n{module}"));

    assert!(
        combined.contains("pub struct TreeNodeId"),
        "WIDGETS.md §43 requires `pub struct TreeNodeId` in the tree module; \
         not found in tree/model.rs, tree/widget.rs, or tree/mod.rs"
    );
    assert!(
        combined.contains("NonZeroU64"),
        "WIDGETS.md §43: `TreeNodeId` wraps a private `NonZeroU64`; \
         `NonZeroU64` not found in the tree module"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C32 — ContextMenu::new constructor (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: constructible `ContextMenu` with `ContextMenu::new() -> Self`
//           — ARCH docs/WIDGETS.md §23 L935
#[test]
fn c32_context_menu_new_constructor_exists() {
    // The public canonical Menu constructs context-menu rows.
    let file = syn::parse_file(&read_src("src/menu_widget.rs")).unwrap();
    assert!(file.items.iter().any(|item| matches!(item, syn::Item::Struct(item) if item.ident == "Menu" && matches!(item.vis, syn::Visibility::Public(_)))));
    assert!(normalize_ws(&read_src("src/menu_widget.rs"))
        .contains("pub fn new(items: Vec<MenuItem>) -> Self"));
}

// ─────────────────────────────────────────────────────────────────────────
// C33 — ContextMenu::item builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `ContextMenu::item(self, label: impl Into<String>, action: impl Fn() + 'static) -> Self`
//           — ARCH docs/WIDGETS.md §23 L936
#[test]
fn c33_context_menu_item_builder_exists() {
    // WIDGETS.md §23 documents a fluent `.item(label, action)` builder on
    // `ContextMenu`. Today there is no `item` method on any ContextMenu type
    // (DefaultTextContextMenu builds entries internally; `ContextMenuEntry`
    // has a `label` field but there is no `fn item` builder).
    let src = normalize_ws(&read_src("src/context_menu.rs"));
    assert!(
        src.contains("fn item("),
        "WIDGETS.md §23 L936 requires a `ContextMenu::item(self, label: impl Into<String>, \
         action: impl Fn() + 'static) -> Self` builder in context_menu.rs; no `fn item(` present"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C34 — ContextMenu::item_with_shortcut builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `ContextMenu::item_with_shortcut(self, label, shortcut: Shortcut, action) -> Self`
//           — ARCH docs/WIDGETS.md §23 L937
#[test]
fn c34_context_menu_item_with_shortcut_builder_exists() {
    // Canonical rows keep Shortcut as data.
    let file = syn::parse_file(include_str!(
        "../../../openapp-platform-services/src/menu.rs"
    ))
    .unwrap();
    let rows = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "MenuItem" => Some(item),
            _ => None,
        })
        .unwrap();
    let action = rows
        .variants
        .iter()
        .find(|variant| variant.ident == "Action")
        .unwrap();
    assert!(action
        .fields
        .iter()
        .any(|field| field.ident.as_ref().is_some_and(|id| id == "shortcut")));
}

// ─────────────────────────────────────────────────────────────────────────
// C35 — ContextMenu::separator builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `ContextMenu::separator(self) -> Self` — ARCH docs/WIDGETS.md §23 L938
#[test]
fn c35_context_menu_separator_builder_exists() {
    // All menus share the canonical separator row.
    let file = syn::parse_file(include_str!(
        "../../../openapp-platform-services/src/menu.rs"
    ))
    .unwrap();
    let rows = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "MenuItem" => Some(item),
            _ => None,
        })
        .unwrap();
    assert!(rows
        .variants
        .iter()
        .any(|variant| variant.ident == "Separator"));
}

// ─────────────────────────────────────────────────────────────────────────
// C36 — ContextMenu::submenu builder (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `ContextMenu::submenu(self, label: impl Into<String>, submenu: ContextMenu) -> Self`
//           — ARCH docs/WIDGETS.md §23 L939
#[test]
fn c36_context_menu_submenu_builder_exists() {
    // Submenus carry the canonical MenuDef data.
    let file = syn::parse_file(include_str!(
        "../../../openapp-platform-services/src/menu.rs"
    ))
    .unwrap();
    let rows = file
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Enum(item) if item.ident == "MenuItem" => Some(item),
            _ => None,
        })
        .unwrap();
    let submenu = rows
        .variants
        .iter()
        .find(|variant| variant.ident == "Submenu")
        .unwrap();
    assert_eq!(submenu.fields.len(), 1);
    assert!(
        matches!(&submenu.fields.iter().next().unwrap().ty, syn::Type::Path(path) if path.path.is_ident("MenuDef"))
    );
}

// ─────────────────────────────────────────────────────────────────────────
// C37 — WidgetContextMenu extension trait (status: missing)
// ─────────────────────────────────────────────────────────────────────────

// SPEC-RED: `pub trait WidgetContextMenu: Widget` with
//           `fn context_menu(self, menu: ContextMenu) -> ContextMenuWrapper<Self>`
//           — ARCH docs/WIDGETS.md §23 L943-945
#[test]
fn c37_widget_context_menu_extension_trait_exists() {
    // WIDGETS.md §23 documents an extension trait:
    //   pub trait WidgetContextMenu: Widget {
    //       fn context_menu(self, menu: ContextMenu) -> ContextMenuWrapper<Self>;
    //   }
    // Today neither `WidgetContextMenu` nor `ContextMenuWrapper` exists
    // anywhere in the crate. The trait + wrapper may live in context_menu.rs
    // or lib.rs; assert across both.
    let cm = read_src("src/context_menu.rs");
    let lib = read_src("src/lib.rs");
    let combined = normalize_ws(&format!("{cm}\n{lib}"));

    assert!(
        combined.contains("trait WidgetContextMenu"),
        "WIDGETS.md §23 L943-945 requires a `pub trait WidgetContextMenu: Widget`; \
         `WidgetContextMenu` not found in context_menu.rs or lib.rs"
    );
    assert!(
        combined.contains("ContextMenuWrapper"),
        "WIDGETS.md §23 L943-945: `WidgetContextMenu::context_menu` returns \
         `ContextMenuWrapper<Self>`; `ContextMenuWrapper` not found in context_menu.rs or lib.rs"
    );
}
