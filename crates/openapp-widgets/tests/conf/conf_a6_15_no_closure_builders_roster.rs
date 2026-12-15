//! ===========================================================================
//! **Card W4 / A6-15 (owner ruling #1)** — NO `pub fn` in the widget surface
//! takes a CLOSURE that stands for an occurrence. The sibling W0 roster only
//! sees the `on_*` SPELLING; this one sees the SHAPE (`impl Fn…` /
//! `FnMut` / `FnOnce` / `Box<dyn Fn…>` anywhere in a public signature), so a
//! callback that hid behind another name (`Toast::action(label, on_click)`,
//! `NotificationBanner::action(label, on_action)`, `Popup::on_dismiss` one
//! crate down) is caught too.
//! ===========================================================================
//!
//! ## What the doctrine permits — the allowlist
//!
//! Ruling #1 draws the line at EVENTS: "something happened" is an
//! `openapp_signals::Event<T>`, "what is" is a `Signal<T>`. A closure that is
//! NOT an event stays legal and is allowlisted below, each entry with its
//! reason. The permitted classes:
//!
//!   * **template / renderer** — `item -> widget`, `item -> label`, a paint
//!     program `(&mut Painter, Size)`: a pure map the widget CALLS to build
//!     or draw, never something that "fires";
//!   * **transformer / predicate / formatter / matcher** — `&T -> String`,
//!     `&Path -> bool`, `(&T, &str) -> Option<MatchScore>`: pure data
//!     functions;
//!   * **scoped borrow accessor** — `with_x(&self, FnOnce(&X) -> R) -> R`: the
//!     closure is the BORROW, called exactly once, synchronously, by the
//!     accessor itself;
//!   * **view / reactive builder** — `dynamic(sig, |k| view)`,
//!     `for_each`, `show`, `suspend`, `loadable`, `Resource::new(fetcher)`:
//!     the closure is the view body / data source of a reactive node.
//!
//! An event-handling **policy** is a NAMED trait object (`DocChromeLayer`; was `DocDragPolicy`, w7-21b), never a closure —
//! the trait coat does not make a closure legal, so no blanket
//! `impl Policy for F: Fn` is allowlisted anywhere. Immutable-input boolean data
//! predicates are classified structurally, including the approved row eligibility
//! queries; their widget/method names need no allow-list entries.
//!
//! ## Idiom — source-presence, comment-blind (AP#15)
//!
//! Reuses the W0 stripper (comments + string literals blanked, line structure
//! kept). A public signature runs from its `pub fn` line to the first line
//! holding the body's `{` (or ending in `;`), and is flagged when it contains a
//! closure bound. Every flagged signature that is not allowlisted is a
//! survivor, listed `file:line: <first signature line>`. A STALE allowlist
//! entry (nothing flagged matches it) fails the run too — the allowlist
//! cannot rot into a blanket pass.
//!
//! ## History — RED at W4 by design, GREEN since W5
//! W4 converted the four survivors the card named (`Toast::action`,
//! `NotificationBanner::action`, the `DismissAction::on_click` field,
//! `PopupWhen::on_dismiss`) and gave `Popup` its `dismissed()` Event, leaving
//! two RED-listed residues. W5 closed both:
//!   * the **menu-command family** is a keyed command model: a row carries
//!     its `ActionId` (`ContextMenuEntry::command(label, id)`,
//!     `ContextMenu::item(label, id)`, `ContextMenuWidget::from_actions`,
//!     `MenuDefaults::item(label, id)`,
//!     `DefaultTextContextMenu::new()`) and
//!     the presenting surface exposes ONE `activated() -> Event<ActionId>`
//!     (`context_menu_activated()` on the text tiers); the framework text rows
//!     drive the crate-private `TextEditOps` policy object in-dispatch;
//!   * **`Popup::on_dismiss`** is gone: the runtime relay applies declarative
//!     `Popup::reset_on_dismiss(signal, value)` writes and `requires_open(flag)`
//!     chain guards (the `Menu` cascade, `MenuButton` hot row and
//!     `CommandPalette` mount slot are data the runtime resets, like
//!     `dismiss_when_open`).
//! GREEN = the residue is gone. DO NOT delete / `#[ignore]` / weaken; do not
//! allowlist an event to make it pass.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use super::conf_a6_15_no_callback_builders_roster::strip_comments_and_strings;

/// `(file basename, fn name, why this closure is not an event)`.
const ALLOWLIST: &[(&str, &str, &str)] = &[
    (
        "button.rs",
        "submits_from",
        "data source (an input source): () -> Option<I> the button reads once at the press to form the submitted input; the occurrence is the press, the task's run is the operation",
    ),
    // PR #218 — the document editors, collections and forms. Each is a pure
    // map, a data source, or a fallible operation the widget CALLS; none is a
    // notification (those are Events on the same types).
    (
        "collection_view.rs",
        "collection_view",
        "key transformer: &Item -> K, and a live template: (item signal, state signal) -> W",
    ),
    (
        "form_support.rs",
        "keyed_form",
        "key transformer: &T -> K, and a template: keyed item -> W (a `for_each` over a form's rows)",
    ),
    (
        "form_validation.rs",
        "with_prepare",
        "reactive builder (the `suspend` / `Resource::new` class): () -> Future the validation summary awaits, and cancels, before it focuses the field; an awaited operation with a completion, never a notification",
    ),
    (
        "kanban_board/mod.rs",
        "move_policy",
        "predicate over immutable inputs: (&KanbanDocument, KanbanMove) -> Result<(), PropertyError>; it admits or refuses a move and publishes nothing (the move itself is the document signal's)",
    ),
    (
        "kanban_board/mod.rs",
        "card_template",
        "live template: (card id, card signal) -> W",
    ),
    (
        "list_view.rs",
        "new_live",
        "live template: (item signal, item state signal) -> W",
    ),
    (
        "number/input_policy.rs",
        "new",
        "parser and formatter: (&str, &Locale) -> Result<T, NumberInputError> and (T, &Locale, precision, grouped) -> String; pure data functions",
    ),
    (
        "paged_collection.rs",
        "new",
        "data source (the `Resource::new(fetcher)` class): page request -> Future<Result<Page, E>>",
    ),
    (
        "paged_collection.rs",
        "scoped",
        "data source (the `Resource::new(fetcher)` class): page request -> Future<Result<Page, E>>",
    ),
    (
        "property_inspector.rs",
        "new",
        "binding functions (the `SignalBinding::with_writer` shape): a read data source () -> PropertyValueState<T> and a fallible writer (&T, T) -> Result; the applied OCCURRENCE is the property's `applied()` Event",
    ),
    (
        "property_inspector.rs",
        "versioned",
        "data source: () -> u64 (the application document's revision)",
    ),
    (
        "property_inspector.rs",
        "reset_with",
        "fallible operation the property CALLS on reset: () -> Result<(), PropertyError>, whose refusal becomes the property's error; no occurrence is published through it",
    ),
    (
        "property_inspector.rs",
        "update_draft",
        "scoped borrow accessor: FnOnce(&mut T), called exactly once, synchronously, by the accessor itself (the `Signal::update` shape)",
    ),
    (
        "property_inspector.rs",
        "property",
        "view builder: () -> Column (the row's editor)",
    ),
    (
        "property_inspector.rs",
        "group",
        "view builder: () -> Column (the group's body)",
    ),
    (
        "tree_grid.rs",
        "tree_grid",
        "template: (node id, column, item) -> W",
    ),
    (
        "reactive.rs",
        "persist_with",
        "fallible writer of a reactive node (the data-sink twin of `Resource::new(fetcher)`): T -> Result<(), PersistError>; the commit's outcome is the binding's `pending_signal` / `error_signal`",
    ),
    ("sheet_view.rs", "edit_source", "data query: cell address -> authored editable source; no publication or occurrence sink"),
    ("sheet_view.rs", "jump_navigation", "data query: active cell and jump intent -> optional target; native selection owns publication"),
    ("sheet_view.rs", "cell_navigation", "data query: active cell and step -> optional eligible target; native navigation owns selection"),
    ("sheet_view.rs", "paste_content", "pure transformer: destination and clipboard text -> proposed cell values; CellWriter owns transaction/publication"),
    ("sheet_view/sheet_context.rs", "context_menu_items", "template: addressed sheet context -> menu row data; activation uses existing menu events"),
    // U4-8: these builders transform menu data; action occurrence callbacks are retired.
    ("platform-services/standard_menus.rs", "file", "data builder: MenuSection -> MenuSection"),
    ("platform-services/standard_menus.rs", "edit", "data builder: MenuSection -> MenuSection"),
    ("platform-services/standard_menus.rs", "window", "data builder: MenuSection -> MenuSection"),
    ("platform-services/standard_menus.rs", "help", "data builder: MenuSection -> MenuSection"),
    ("platform-services/standard_menus.rs", "menu", "data builder: MenuSection -> MenuSection"),

    (
        "breadcrumb.rs",
        "icon",
        "transformer: &T -> Option<Icon> (segment glyph)",
    ),
    ("chip/group.rs", "chip_builder", "template: &T -> Chip"),
    (
        "chart/mod.rs",
        "point_formatter",
        "formatter: (ChartPoint, &Locale) -> Option<String> (hover and accessible readout projection, no EventCtx)",
    ),
    (
        "code_area.rs",
        "highlighter",
        "transformer: source text -> highlight spans",
    ),
    // Card `w6-07b`: `column_view.rs::cell_template` is gone — the cell fn is
    // a constructor argument (`column_view(model, cell)`), a data query.
    ("combobox.rs", "option_label", "transformer: &T -> String"),
    (
        "combobox.rs",
        "option_display",
        "formatter: &T -> String (pure per-row display projection, no EventCtx; the stored value stays option_label)",
    ),
    (
        "combobox.rs",
        "option_typeface",
        "transformer: &T -> Option<String>",
    ),
    (
        "combobox.rs",
        "option_renderer",
        "renderer: option -> row widget",
    ),
    (
        "combobox.rs",
        "matcher",
        "matcher: (&T, &str) -> Option<MatchScore>",
    ),
    (
        "font_picker.rs",
        "families_lazy",
        "data source: () -> Vec<String> (a pure lazy option-pool provider run once on first open, no EventCtx; the default host enumeration uses it)",
    ),
    (
        "command_palette.rs",
        "matcher",
        "matcher: (&I, &str) -> Option<MatchScore>",
    ),
    (
        "command_palette.rs",
        "item_renderer",
        "renderer: (&I, &MatchScore) -> widget",
    ),
    (
        "custom_paint.rs",
        "new",
        "paint program: (&mut Painter, Size)",
    ),
    (
        "custom_paint.rs",
        "custom_paint",
        "paint program: (&mut Painter, Size)",
    ),
    // w6-05b3b — `grid_view.rs` / `GridWidgetHost::new` retired; the widget
    // cells' template is `SheetView::widget_cells` (below).
    (
        "inline_file_picker.rs",
        "filter",
        "predicate: &Path -> bool",
    ),
    ("list_view.rs", "new", "template: &Item -> W"),
    ("list_view.rs", "list_view", "template: &Item -> W"),
    // w3-03: `pseudo_state_paint.rs::with_disabled_dim_layer` is deleted (the
    // disabled dim is the runtime's state layer).
    (
        "reorderable_column.rs",
        "reorderable_column",
        "template: &T -> W (+ key fn)",
    ),
    // U4-12 retired page_workspace/page_card/page_overlay in favor of named chrome and SurfaceStyle.
    // The Handle owns the page-layout borrow door.
    (
        "rich_doc_area/handle.rs",
        "with_page_layout",
        "scoped borrow accessor (FnOnce, called once, sync)",
    ),
    (
        "rich_doc_area/handle.rs",
        "with_history",
        "scoped borrow accessor (FnOnce, called once, sync)",
    ),
    // The context menu is one public extension-trait declaration.
    ("context_menu.rs", "context_menu", "template: (&MenuRequest, MenuDefaults) -> optional menu DATA"),
    (
        "sheet_view.rs",
        "column_formatter",
        "formatter: &CellValue -> String",
    ),
    (
        "sheet_view.rs",
        "fill_content",
        "transformer: (source, target) -> Option<String>",
    ),
    // w6-05b3b — the widget-hosting cells' template.
    (
        "sheet_diagonals.rs",
        "visit_diagonal_fragments",
        "read-only synchronous geometry visitor: borrowed clipped polygon points; not stored, no EventCtx, occurrence or publication",
    ),
    (
        "sheet_view.rs",
        "widget_cells",
        "template: (CellAddr, ContentId, ReadSignal<ItemState>) -> widget",
    ),
    ("table_view.rs", "cell_template", "template: &Item -> W"),
    (
        "text.rs",
        "text_fn",
        "derived text source: () -> String, read reactively",
    ),
    (
        "toolbar.rs",
        "child_with_popup_builder",
        "template: overflow popup content",
    ),
    (
        "tree/widget.rs",
        "walk_visible",
        "read-only visitor over visible rows (query, sync)",
    ),
    // Card `w6-07b`: `tree/widget.rs::cell_template` is gone — the cell fn is
    // a constructor argument (`tree(model, cell)`), a data query.
    ("virtual_list/widget.rs", "new", "template: &Item -> W"),
    (
        "virtual_list/widget.rs",
        "virtual_list",
        "template: &Item -> W",
    ),
    // openapp-widget popup surface (one crate down) — the reactive VIEW builders.
    ("reactive.rs", "dynamic", "view builder: &K -> W"),
    ("reactive.rs", "dynamic", "view builder: &K -> W"),
    ("reactive.rs", "dynamic", "view builder: (&K, &S) -> W"),
    (
        "reactive.rs",
        "dynamic",
        "view builder: (&K, &S) -> W",
    ),
    (
        "signal_mounted_popup.rs",
        "popup_when",
        "view builder: () -> popup content",
    ),
    ("reactive.rs", "crossfade", "view builder: &K -> W"),
    ("reactive.rs", "crossfade_from", "view builder: &K -> W"),
    (
        "reactive.rs",
        "for_each",
        "view builder: item -> W (+ key fn)",
    ),
    ("reactive.rs", "show", "view builder: () -> W"),
    // Launch-widgets heat, lane D: the popover's body, built afresh per open.
    ("popover.rs", "popover", "view builder: () -> W"),
    (
        "reactive.rs",
        "suspend",
        "view builder: loading / ready arms",
    ),
    (
        "reactive.rs",
        "loadable",
        "view builder: idle / loading / ready / failed arms",
    ),
    (
        "reactive.rs",
        "new_tracked",
        "Resource fetcher: () -> future (data source)",
    ),
    (
        "reactive.rs",
        "with_app_id",
        "scoped run: FnOnce() -> R, called once, sync",
    ),
];

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `Fn(` / `FnMut(` / `FnOnce(` / `dyn Fn…` with a non-identifier char in
/// front — so `SomeFn(` and `Fnord(` do not count.
fn lexical_closure_bound(sig: &str) -> bool {
    let b = sig.as_bytes();
    let mut from = 0;
    while let Some(off) = sig[from..].find("Fn") {
        let i = from + off;
        let prev_ident = i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_');
        let rest = &sig[i + 2..];
        let is_bound = rest.starts_with('(')
            || rest.starts_with("Mut(")
            || rest.starts_with("Once(")
            || rest.starts_with("Mut<")
            || rest.starts_with("Once<");
        if !prev_ident && is_bound {
            return true;
        }
        from = i + 2;
    }
    false
}

// Inspect callable INPUTS and their generic bounds. A returned read handle
// is not an argument accepting application event code. Parse failures remain
// conservatively visible to the old lexical detector.
fn has_closure_bound(sig: &str) -> bool {
    use syn::visit::Visit;
    let declaration = sig
        .split('{')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(';');
    let Ok(function) = syn::parse_str::<syn::ItemFn>(&format!("{declaration} {{}}")) else {
        return lexical_closure_bound(sig);
    };
    struct Inputs(bool);
    impl<'ast> Visit<'ast> for Inputs {
        fn visit_trait_bound(&mut self, bound: &'ast syn::TraitBound) {
            if bound
                .path
                .segments
                .last()
                .is_some_and(|s| matches!(s.ident.to_string().as_str(), "Fn" | "FnMut" | "FnOnce"))
            {
                self.0 = true;
            }
            syn::visit::visit_trait_bound(self, bound);
        }
        fn visit_type_bare_fn(&mut self, _: &'ast syn::TypeBareFn) {
            self.0 = true;
        }
    }
    let mut inputs = Inputs(false);
    for argument in &function.sig.inputs {
        inputs.visit_fn_arg(argument);
    }
    inputs.visit_generics(&function.sig.generics);
    inputs.0
}

// A value projection receives and returns explicit Local geometry. It cannot
// receive an EventCtx, mutate borrowed inputs, or return an event occurrence.
// Validate actual type structure; no method/widget spelling is exempted.
fn only_local_geometry_queries(sig: &str) -> bool {
    use syn::visit::Visit;
    fn names(path: &syn::Path) -> Vec<String> {
        path.segments.iter().map(|s| s.ident.to_string()).collect()
    }
    fn local_rect(ty: &syn::Type) -> bool {
        let syn::Type::Path(p) = ty else {
            return false;
        };
        if p.qself.is_some() {
            return false;
        }
        let path = names(&p.path).join("::");
        if !matches!(
            path.as_str(),
            "Rect" | "openapp_geo::space::Rect" | "openapp::space::Rect"
        ) {
            return false;
        }
        let Some(last) = p.path.segments.last() else {
            return false;
        };
        let syn::PathArguments::AngleBracketed(args) = &last.arguments else {
            return false;
        };
        if args.args.len() != 1 {
            return false;
        }
        let Some(syn::GenericArgument::Type(syn::Type::Path(marker))) = args.args.first() else {
            return false;
        };
        marker.qself.is_none()
            && marker
                .path
                .segments
                .iter()
                .all(|s| matches!(s.arguments, syn::PathArguments::None))
            && matches!(
                names(&marker.path).join("::").as_str(),
                "Local" | "openapp_geo::space::Local" | "openapp::space::Local"
            )
    }
    fn optional_local_rect(ty: &syn::Type) -> bool {
        let syn::Type::Path(p) = ty else {
            return false;
        };
        if p.qself.is_some()
            || !matches!(
                names(&p.path).join("::").as_str(),
                "Option" | "std::option::Option" | "core::option::Option"
            )
        {
            return false;
        }
        let syn::PathArguments::AngleBracketed(args) = &p.path.segments.last().unwrap().arguments
        else {
            return false;
        };
        args.args.len() == 1
            && matches!(args.args.first(), Some(syn::GenericArgument::Type(ty)) if local_rect(ty))
    }
    struct Queries {
        found: bool,
        valid: bool,
    }
    impl<'ast> Visit<'ast> for Queries {
        fn visit_type_bare_fn(&mut self, _: &'ast syn::TypeBareFn) {
            self.valid = false;
        }
        fn visit_trait_bound(&mut self, bound: &'ast syn::TraitBound) {
            if let Some(segment) = bound.path.segments.last() {
                if matches!(
                    segment.ident.to_string().as_str(),
                    "Fn" | "FnMut" | "FnOnce"
                ) {
                    self.found = true;
                    self.valid &= segment.ident == "Fn"
                        && matches!(&segment.arguments,
                        syn::PathArguments::Parenthesized(args) if args.inputs.len() == 1
                            && args.inputs.first().is_some_and(local_rect)
                            && matches!(&args.output,syn::ReturnType::Type(_,ty) if optional_local_rect(ty)));
                }
            }
            syn::visit::visit_trait_bound(self, bound);
        }
    }
    let declaration = sig
        .split('{')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(';');
    let Ok(function) = syn::parse_str::<syn::ItemFn>(&format!("{declaration} {{}}")) else {
        return false;
    };
    let mut queries = Queries {
        found: false,
        valid: true,
    };
    for argument in &function.sig.inputs {
        queries.visit_fn_arg(argument);
    }
    queries.visit_generics(&function.sig.generics);
    queries.found && queries.valid
}

/// A DATA query — row eligibility (`-> bool`), a row's key (`-> K`, card
/// `w5-24`) — is a synchronous query over immutable input that RETURNS A
/// VALUE, not an occurrence callback: no context, no `&mut`, no
/// `FnMut`/`FnOnce`, and a result that is not `()`. Classify the signature,
/// never a widget/method name. Every closure in the signature must satisfy
/// the query shape.
fn only_data_queries(sig: &str) -> bool {
    let code: String = sig.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = code.as_bytes();
    let mut from = 0;
    let mut found = false;
    while let Some(offset) = code[from..].find("Fn") {
        let at = from + offset;
        from = at + 2;
        if at > 0
            && (bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_')
            && !code[..at].ends_with("impl")
            && !code[..at].ends_with("dyn")
        {
            continue;
        }
        let tail = &code[from..];
        if tail.starts_with("Mut(")
            || tail.starts_with("Once(")
            || tail.starts_with("Mut<")
            || tail.starts_with("Once<")
        {
            return false;
        }
        if !tail.starts_with('(') {
            continue;
        }
        let mut depth = 1;
        let mut end = from + 1;
        while end < bytes.len() && depth > 0 {
            match bytes[end] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ => {}
            }
            end += 1;
        }
        if depth != 0 {
            return false;
        }
        let args = &code[from + 1..end - 1];
        let immutable = |arg: &str| {
            arg.starts_with('&')
                && !arg.starts_with("&mut")
                && !arg.starts_with("&'")
                && !arg.contains("EventCtx")
                && !arg.contains("&mut")
        };
        // The arguments split at TOP-LEVEL commas: a generic argument list
        // (`&TableRow<'_,M>`, card `w6-07b`) is one argument.
        let args = top_level_args(args);
        if !args.iter().any(|arg| immutable(arg))
            || !args.iter().all(|arg| immutable(arg) || *arg == "usize")
        {
            return false;
        }
        let Some(value) = code[end..].strip_prefix("->") else {
            return false;
        };
        if value.is_empty() || value.starts_with("()") {
            return false;
        }
        found = true;
        from = end + 2;
    }
    found
}

/// A configured popup VALUE factory is a view builder, not an occurrence:
/// immutable `Fn() -> Popup`, with no event/data callback mixed into the same
/// signature. Parse the actual bound/output types; no widget or method-name
/// exemption. Other data queries retain their separate existing classifier.
fn only_popup_value_factories(sig: &str) -> bool {
    use syn::visit::Visit;
    fn popup_carrier(ty: &syn::Type) -> bool {
        let syn::Type::Path(path) = ty else {
            return false;
        };
        if path.qself.is_some()
            || path
                .path
                .segments
                .iter()
                .any(|segment| !matches!(segment.arguments, syn::PathArguments::None))
        {
            return false;
        }
        let names: Vec<_> = path
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        matches!(
            names
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice(),
            ["Popup"]
                | ["crate", "Popup"]
                | ["crate", "popup", "Popup"]
                | ["openapp_widget", "Popup"]
        )
    }
    fn activation_read(ty: &syn::Type) -> bool {
        let syn::Type::Path(path) = ty else {
            return false;
        };
        let Some(segment) = path.path.segments.last() else {
            return false;
        };
        if segment.ident != "Signal" || path.qself.is_some() {
            return false;
        }
        let names = path
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>();
        if !matches!(
            names
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
                .as_slice(),
            ["Signal"]
                | ["crate", "Signal"]
                | ["openapp_signals", "Signal"]
                | ["openapp_widget", "Signal"]
        ) {
            return false;
        }
        let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
            return false;
        };
        args.args.len() == 1
            && matches!(args.args.first(),Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.is_ident("bool"))
    }
    struct Bounds {
        found: bool,
        valid: bool,
        widget_types: std::collections::BTreeSet<String>,
    }
    impl<'ast> Visit<'ast> for Bounds {
        fn visit_type_bare_fn(&mut self, _: &'ast syn::TypeBareFn) {
            // A fn pointer is still a callback when paired with a value factory.
            // Do not let the one permitted Fn bound launder that second door.
            self.valid = false;
        }
        fn visit_trait_bound(&mut self, bound: &'ast syn::TraitBound) {
            if let Some(segment) = bound.path.segments.last() {
                if matches!(
                    segment.ident.to_string().as_str(),
                    "Fn" | "FnMut" | "FnOnce"
                ) {
                    self.found = true;
                    let value_factory = matches!(&segment.arguments,
                        syn::PathArguments::Parenthesized(args) if args.inputs.is_empty()
                            && matches!(&args.output, syn::ReturnType::Type(_, ty) if popup_carrier(ty)));
                    let guarded_widget_factory = matches!(&segment.arguments,
                        syn::PathArguments::Parenthesized(args) if args.inputs.len()==1 && activation_read(&args.inputs[0])
                            && matches!(&args.output,syn::ReturnType::Type(_,ty) if matches!(&**ty,syn::Type::Path(p) if p.path.get_ident().is_some_and(|id|self.widget_types.contains(&id.to_string())))));
                    self.valid &= (segment.ident == "Fn" && value_factory)
                        || (segment.ident == "FnOnce" && guarded_widget_factory);
                }
            }
            syn::visit::visit_trait_bound(self, bound);
        }
    }
    // scan_file includes the opening body brace (possibly an entire one-line
    // body). The existing scanner's signature boundary owns that distinction.
    let declaration = sig
        .split('{')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(';');
    let Ok(function) = syn::parse_str::<syn::ItemFn>(&format!("{declaration} {{}}")) else {
        return false;
    };
    let widget_types=function.sig.generics.type_params().filter(|param|param.bounds.iter().any(|bound|
        matches!(bound,syn::TypeParamBound::Trait(t) if matches!(t.path.segments.iter().map(|s|s.ident.to_string()).collect::<Vec<_>>().iter().map(String::as_str).collect::<Vec<_>>().as_slice(),["Widget"]|["crate","Widget"]|["openapp_widget","Widget"]))))
        .map(|param|param.ident.to_string()).collect();
    let mut bounds = Bounds {
        found: false,
        valid: true,
        widget_types,
    };
    bounds.visit_signature(&function.sig);
    bounds.found && bounds.valid
}

/// A whitespace-free argument list split at its depth-0 commas (commas inside
/// `<…>`, `(…)` or `[…]` belong to one argument).
fn top_level_args(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in args.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&args[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&args[start..]);
    out
}

/// Borrow-scoped document work is a command, not an occurrence callback.
/// Classify its full typed signature: borrowed receiver, optional revision,
/// one non-retained FnOnce over the native edit/state, and typed outcome.
/// No method name or source file grants this classification.
fn only_document_work(signature: &str) -> bool {
    fn type_name(ty: &syn::Type, expected: &str) -> bool {
        matches!(ty,syn::Type::Path(path)if path.path.segments.last().is_some_and(|part|part.ident==expected))
    }
    fn mutable(ty: &syn::Type, expected: &str) -> bool {
        matches!(ty,syn::Type::Reference(reference)if reference.mutability.is_some()&&type_name(&reference.elem,expected))
    }
    fn result_of(ty: &syn::Type, expected: &str) -> bool {
        let syn::Type::Path(path) = ty else {
            return false;
        };
        let Some(segment) = path.path.segments.last() else {
            return false;
        };
        let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
            return false;
        };
        segment.ident == "Result"
            && arguments.args.len() == 2
            && matches!(&arguments.args[0],syn::GenericArgument::Type(ty)if type_name(ty,expected))
    }
    let signature = signature.trim().trim_end_matches(['{', ';']).trim();
    let Ok(function) = syn::parse_str::<syn::ImplItemFn>(&format!("{signature} {{}}")) else {
        return false;
    };
    let inputs: Vec<_> = function.sig.inputs.iter().collect();
    if !matches!(inputs.first(),Some(syn::FnArg::Receiver(receiver))if receiver.reference.is_some())
        || !(inputs.len() == 2 || inputs.len() == 3)
    {
        return false;
    }
    if inputs.len() == 3
        && !matches!(inputs[1],syn::FnArg::Typed(input)if type_name(&input.ty,"u64"))
    {
        return false;
    }
    let Some(syn::FnArg::Typed(input)) = inputs.last() else {
        return false;
    };
    let syn::Type::ImplTrait(callback) = &*input.ty else {
        return false;
    };
    if callback.bounds.len() != 1 {
        return false;
    }
    let syn::TypeParamBound::Trait(bound) = &callback.bounds[0] else {
        return false;
    };
    let Some(segment) = bound.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::Parenthesized(arguments) = &segment.arguments else {
        return false;
    };
    if segment.ident != "FnOnce"
        || arguments.inputs.len() != 2
        || !mutable(&arguments.inputs[0], "SharedRichDocEdit")
        || !mutable(&arguments.inputs[1], "DocEditState")
        || !matches!(&arguments.output,syn::ReturnType::Type(_,ty)if type_name(ty,"Result"))
    {
        return false;
    }
    let syn::ReturnType::Type(_, outcome) = &function.sig.output else {
        return false;
    };
    result_of(outcome, "DocTransactionOutcome")
}

/// A flagged public signature: `(file basename-ish key, fn name, line, first line)`.
struct Flagged {
    key: String,
    name: String,
    line: usize,
    head: String,
    data_predicate: bool,
    popup_value_factory: bool,
    local_geometry_query: bool,
    document_work: bool,
}

fn scan_file(path: &Path, key: &str, out: &mut Vec<Flagged>) {
    let raw =
        fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    let code = strip_comments_and_strings(&raw);
    let lines: Vec<&str> = code.lines().collect();

    // U4-5: public extension-trait defaults are API declarations too, not an escape from this census.
    use syn::spanned::Spanned;
    let file = syn::parse_file(&raw).expect("widget source parses");
    for item in file.items {
        let syn::Item::Trait(item) = item else {
            continue;
        };
        if !matches!(item.vis, syn::Visibility::Public(_)) {
            continue;
        }
        for method in item.items {
            let syn::TraitItem::Fn(method) = method else {
                continue;
            };
            let start = method.sig.span().start().line - 1;
            let end = method.sig.span().end().line;
            let sig = lines[start..end].join("\n");
            if has_closure_bound(&sig) {
                out.push(Flagged {
                    key: key.to_string(),
                    name: method.sig.ident.to_string(),
                    line: start + 1,
                    head: sig.clone(),
                    data_predicate: only_data_queries(&sig),
                    popup_value_factory: only_popup_value_factories(&sig),
                    local_geometry_query: only_local_geometry_queries(&sig),
                    document_work: only_document_work(&sig),
                });
            }
        }
    }
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim_start();
        let is_pub_fn = t.starts_with("pub fn ")
            || t.starts_with("pub const fn ")
            || t.starts_with("pub unsafe fn ");
        if !is_pub_fn {
            i += 1;
            continue;
        }
        let mut sig = String::new();
        let mut j = i;
        while j < lines.len() {
            sig.push_str(lines[j]);
            sig.push('\n');
            let e = lines[j].trim_end();
            if e.contains('{') || e.ends_with(';') {
                break;
            }
            j += 1;
        }
        if has_closure_bound(&sig) {
            let after = t.split("fn ").nth(1).unwrap_or("");
            let name: String = after
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            out.push(Flagged {
                key: key.to_string(),
                name,
                line: i + 1,
                head: t.trim_end().to_string(),
                data_predicate: only_data_queries(&sig),
                popup_value_factory: only_popup_value_factories(&sig),
                local_geometry_query: only_local_geometry_queries(&sig),
                document_work: only_document_work(&sig),
            });
        }
        i = j + 1;
    }
}

/// Every flagged public signature under this crate's `src/` plus the popup
/// surface of `openapp-widget` (`popup.rs`, `reactive.rs`, `signal_mounted_popup.rs`).
fn flagged_public_fns() -> Vec<Flagged> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_root = manifest.join("src");
    let mut files = Vec::new();
    collect_rs(&src_root, &mut files);
    assert!(
        files.len() > 50,
        "source walk found only {} files — the walk is broken",
        files.len()
    );
    let mut out = Vec::new();
    for path in &files {
        let key = path
            .strip_prefix(&src_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        scan_file(path, &key, &mut out);
    }
    for f in ["popup.rs", "reactive.rs", "signal_mounted_popup.rs"] {
        let p = manifest.join("../openapp-widget/src").join(f);
        assert!(p.is_file(), "popup surface file missing: {}", p.display());
        scan_file(&p, f, &mut out);
    }
    for file in ["menu.rs", "standard_menus.rs"] {
        scan_file(
            &manifest.join("../openapp-platform-services/src").join(file),
            &format!("platform-services/{file}"),
            &mut out,
        );
    }
    out
}

fn menu_data_template(sig: &str) -> bool {
    let code: String = sig.chars().filter(|c| !c.is_whitespace()).collect();
    code.contains("implFn(&MenuRequest,MenuDefaults)->Option<Menu>")
        && code.matches("Fn").count() == 1
}
fn allowlisted(f: &Flagged) -> bool {
    if f.name == "context_menu" && !menu_data_template(&f.head) {
        return false;
    }
    ALLOWLIST
        .iter()
        .any(|(file, name, _)| *file == f.key && *name == f.name)
}

/// OWNER RULING #1 / A6-15 (shape half): no public widget fn takes a closure
/// that stands for an occurrence. RED at W4 by design — see the module docs
/// for the two listed residues.
#[test]
fn no_pub_fn_takes_an_event_closure_in_the_widget_surface() {
    assert!(menu_data_template(
        "pub fn context_menu(policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>) -> Self"
    ));
    for event in ["pub fn context_menu(policy: impl Fn(&MenuRequest, MenuDefaults))", "pub fn context_menu(policy: impl FnMut(&MenuRequest, MenuDefaults) -> Option<Menu>)", "pub fn context_menu(policy: impl Fn(&MenuRequest, MenuDefaults) -> Option<Menu>, event: impl Fn())"] {
        assert!(!menu_data_template(event), "occurrence callback remains rejected: {event}");
    }

    for query in [
        "pub fn query(f: impl Fn(&T) -> bool)",
        "pub fn query(f: impl Fn(&M, usize) -> bool)",
        "pub fn query(f: impl Fn(&T) -> boolish)",
        "pub fn query(s: Signal<Selection<K>>, key: impl Fn(&T) -> K + 'static)",
        "pub fn query(s: Signal<Selection<K>>, key: impl Fn(&M, usize) -> K)",
        // Card `w6-07b` — the one row argument: a borrowed row view.
        "pub fn query(f: impl Fn(&TableRow<'_, M>) -> bool + 'static)",
        "pub fn query(s: Signal<Selection<K2>>, key: impl Fn(&TableRow<'_, M>) -> K2 + 'static)",
        "pub fn query(f: impl Fn(&CellRef<'_>) -> bool + 'static)",
    ] {
        assert!(only_data_queries(query), "immutable data query: {query}");
    }
    for callback in [
        "pub fn query(f: impl Fn(&T))",
        "pub fn query(f: impl Fn(&mut T) -> bool)",
        "pub fn query(f: impl FnMut(&T) -> bool)",
        "pub fn query(f: impl Fn(&'a mut T) -> bool)",
        "pub fn query(f: impl SomeFn(&T) -> bool)",
        "pub fn query(f: impl FnOnce(&T) -> bool)",
        "pub fn query(f: impl Fn(&EventCtx) -> bool)",
        "pub fn query(f: impl Fn() -> bool)",
        "pub fn query(f: impl Fn(&T) -> ())",
        "pub fn query(f: impl Fn(&T) -> bool, event: impl Fn(&T))",
        "pub fn query(key: impl Fn(&T) -> K, event: impl Fn(&T))",
    ] {
        assert!(
            !only_data_queries(callback),
            "occurrence callback must remain classified: {callback}"
        );
    }

    let flagged = flagged_public_fns();
    let survivors: Vec<String> = flagged
        .iter()
        .filter(|f| {
            !allowlisted(f)
                && !f.data_predicate
                && !f.popup_value_factory
                && !f.local_geometry_query
                && !f.document_work
        })
        .map(|f| format!("{}:{}: {}", f.key, f.line, f.head))
        .collect();
    assert!(
        survivors.is_empty(),
        "OWNER RULING #1 (A6-15): NO widget builder takes a callback — a transient \
         occurrence is an `openapp_signals::Event<T>` accessor (`clicked()`, `dismissed()`, \
         `action_activated()`), state is a `Signal<T>`. {} public fn(s) still take an \
         event-shaped closure (W4 RED-listed residue: the menu-command family + the \
         `Popup::on_dismiss` runtime relay — see the module docs):\n  {}",
        survivors.len(),
        survivors.join("\n  ")
    );
}

/// The allowlist cannot rot: every entry must still match a flagged public
/// fn (an entry for a fn that no longer takes a closure, or was renamed, is a
/// stale pass-through and fails here).
#[test]
fn allowlist_entries_all_match_a_live_closure_taking_pub_fn() {
    let flagged = flagged_public_fns();
    let stale: Vec<String> = ALLOWLIST
        .iter()
        .filter(|(file, name, _)| !flagged.iter().any(|f| f.key == *file && f.name == *name))
        .map(|(file, name, why)| format!("{file}::{name} ({why})"))
        .collect();
    assert!(
        stale.is_empty(),
        "stale allowlist entries (no flagged fn matches):\n  {}",
        stale.join("\n  ")
    );
    // And the walk genuinely sees the allowlisted templates (not a blind pass).
    assert!(
        flagged.len() >= ALLOWLIST.len(),
        "walk flagged {} < allowlist {}",
        flagged.len(),
        ALLOWLIST.len()
    );
}

/// Pin the detector: comment-blind, name-blind, bound-shape-aware.
#[test]
fn detector_flags_closure_bounds_and_ignores_comments_and_lookalikes() {
    let sample = r##"
impl W {
    /// pub fn doc_only(self, f: impl Fn()) -> Self
    // pub fn line_comment(self, f: Box<dyn FnMut()>) -> Self
    pub fn action(mut self, label: impl Into<String>, on_click: impl Fn() + 'static) -> Self {
        self
    }
    pub fn lookalike(self, x: SomeFn, y: Fnord) -> Self { self }
    pub fn boxed(self, f: Box<dyn FnOnce(u32) -> u32 + 'static>) -> Self { self }
    pub fn multi<F>(
        self,
        f: F,
    ) -> Self
    where
        F: FnMut(&str) + 'static,
    {
        self
    }
    pub fn plain(self, s: &str) -> Self { self }
}
"##;
    let code = strip_comments_and_strings(sample);
    let dir = std::env::temp_dir().join(format!("a6_15_closure_detector_{}", std::process::id()));
    fs::create_dir_all(&dir).expect("tmp dir");
    let p = dir.join("sample.rs");
    fs::write(&p, &code).expect("write sample");
    let mut out = Vec::new();
    scan_file(&p, "sample.rs", &mut out);
    let _ = fs::remove_dir_all(&dir);
    let names: Vec<&str> = out.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["action", "boxed", "multi"],
        "flagged: {names:?}"
    );
}

/// The permitted value carrier, not a function name, distinguishes this view
/// factory. A one-shot Widget body may receive only its activation Signal;
/// occurrence callbacks and extra callback doors do not pass.
#[test]
fn popup_value_factory_classifier_preserves_the_event_and_query_boundary() {
    assert!(only_popup_value_factories("pub fn arbitrary<W: Widget + 'static>(point: Point, body: impl FnOnce(Signal<bool>) -> W + 'static) -> Self {"));
    for callback in [
        "pub fn unrelated<W: Clone>(body: impl FnOnce(Signal<bool>) -> W) -> Self {",
        "pub fn unrelated<W: fake::Widget>(body: impl FnOnce(Signal<bool>) -> W) -> Self {",
        "pub fn unrelated<W: Widget>(body: impl FnOnce(fake::Signal<bool>) -> W) -> Self {",
        "pub fn unrelated<W: Widget>(body: impl FnOnce(EventCtx) -> W) -> Self {",
        "pub fn unrelated<W: Widget>(body: impl FnMut(Signal<bool>) -> W) -> Self {",
        "pub fn unrelated<W: Widget>(body: impl FnOnce(Signal<bool>) -> W, fired: impl Fn()) -> Self {",
    ] {assert!(!only_popup_value_factories(callback),"guarded widget factory must remain typed: {callback}");}

    for factory in [
        "pub fn arbitrary(open: Signal<bool>, build: impl Fn() -> Popup + 'static) -> Self",
        "pub fn unrelated_name(build: Box<dyn Fn() -> openapp_widget::Popup>) -> Self",
        "pub fn configured<F>(build: F) -> Self where F: Fn() -> crate::popup::Popup + 'static",
        "pub fn pair(a: impl Fn() -> crate::Popup, b: impl Fn() -> Popup) -> Self",
        "pub fn configured(build: impl Fn() -> Popup, handle: u64) -> Self",
    ] {
        assert!(
            only_popup_value_factories(factory),
            "actual popup value factory: {factory}"
        );
        assert!(
            !only_data_queries(factory),
            "the immutable-input query classification stays separate"
        );
    }
    for callback in [
        "pub fn arbitrary(f: impl FnMut() -> Popup) -> Self",
        "pub fn arbitrary(f: impl FnOnce() -> Popup) -> Self",
        "pub fn arbitrary(f: impl Fn()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> ()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> bool) -> Self",
        "pub fn arbitrary(f: impl Fn() -> PopupData) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Option<Popup>) -> Self",
        "pub fn arbitrary(f: impl Fn() -> unrelated::Popup) -> Self",
        "pub fn arbitrary(f: impl Fn(&EventCtx) -> Popup) -> Self",
        "pub fn arbitrary(f: impl Fn(&T) -> Popup) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: impl Fn()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: fn()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: unsafe fn()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: extern \"C\" fn()) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: Option<fn()>) -> Self",
        "pub fn arbitrary(f: impl Fn() -> Popup, event: impl Fn(&T) -> bool) -> Self",
        "pub fn arbitrary<F,G>(f: F, event: G) -> Self where F: Fn() -> Popup, G: FnMut()",
        "pub fn arbitrary(f: impl SomeFn() -> Popup) -> Self",
    ] {
        assert!(
            !only_popup_value_factories(callback),
            "non-factory stays audited: {callback}"
        );
    }
    assert!(
        !only_data_queries("pub fn query(f: impl Fn() -> bool)"),
        "a zero-argument bool closure does not become an immutable-input query"
    );
    let parsed = strip_comments_and_strings(
        "// pub fn decoy(f: impl Fn() -> Popup) -> Self\npub fn action(f: impl Fn()) -> Self {",
    );
    assert!(
        !only_popup_value_factories(&parsed),
        "a comment cannot declare the returned carrier"
    );
    let flagged = flagged_public_fns();
    let factories: Vec<_> = flagged.iter().filter(|f| f.popup_value_factory).collect();
    assert!(
        !factories.is_empty(),
        "the real source walk must find a consumed popup value factory"
    );
    assert!(
        factories.iter().all(|f| !f.data_predicate),
        "the new shape is not a query exemption"
    );
}

#[test]
fn callable_input_detector_separates_returned_handles_and_event_arguments() {
    assert!(!has_closure_bound(
        "pub fn handle(&self) -> Rc<dyn Fn() -> Option<Rc<Vec<Rect<Visual>>>> >"
    ));
    assert!(has_closure_bound(
        "pub fn hook(f: impl Fn()) -> Rc<dyn Fn() -> bool>"
    ));
    assert!(has_closure_bound("pub fn hook<F: Fn()>(f: F)"));
    assert!(has_closure_bound("pub fn hook(f: fn())"));
}

#[test]
fn local_geometry_query_classifier_rejects_event_mutation_and_wrong_space() {
    let good = "pub fn project(read: impl Fn(openapp_geo::space::Rect<openapp_geo::space::Local>) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>>)";
    assert!(has_closure_bound(good));
    assert!(only_local_geometry_queries(good));
    for bad in [
        good.replace("Fn(", "FnMut("),
        good.replace("Fn(", "FnOnce("),
        good.replace("Local", "Window"),
        good.replace("Local", "Committed"),
        good.replace("Fn(openapp_geo", "Fn(&mut openapp_geo"),
        "pub fn project(read: impl Fn(Rect<Local>))".into(),
        "pub fn project(read: impl Fn(Rect<Local>) -> ())".into(),
        "pub fn project(read: impl Fn(Rect<Local>) -> Option<Rect<Local>>, event: impl Fn())"
            .into(),
        "pub fn project(read: impl Fn(Rect<Local>) -> Option<Rect<Local>>, event: fn())".into(),
        "pub fn project(read: impl Fn(&EventCtx) -> Option<Rect<Local>>)".into(),
        "pub fn project(read: impl Fn(Evil::Rect<Local>) -> Option<Rect<Local>>)".into(),
    ] {
        assert!(
            !only_local_geometry_queries(&bad),
            "non-query admitted: {bad}"
        );
    }
}

#[test]
fn synchronous_document_work_is_typed_and_never_a_retained_builder_callback() {
    let work = "pub fn transaction<R,E>(&self, revision:u64, f:impl FnOnce(&mut SharedRichDocEdit<'_>, &mut DocEditState)->Result<R,E>)->Result<DocTransactionOutcome<R>,DocTransactionError<E>>";
    assert!(only_document_work(work));
    let update = work
        .replace("transaction", "update")
        .replace("&self, revision:u64,", "&mut self,");
    assert!(only_document_work(&update));
    for invalid in [
        work.replace("FnOnce", "FnMut"),
        work.replace("FnOnce", "Fn"),
        work.replace("&self", "self"),
        work.replace("&mut DocEditState", "&mut EventCtx"),
        work.replace("&mut SharedRichDocEdit", "&SharedRichDocEdit"),
        work.replace("->Result<R,E>", "->Result<R,E> + 'static"),
        work.replace(
            "Result<DocTransactionOutcome<R>,DocTransactionError<E>>",
            "Self",
        ),
        work.replace("f:impl", "event:impl Fn(), f:impl"),
    ] {
        assert!(
            !only_document_work(&invalid),
            "event/builder must stay classified: {invalid}"
        );
    }
}
