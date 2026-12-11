//! U4-4: one reactive permission store and six uniform editor doors.
#![forbid(unsafe_code)]
use crate::rda_source;
use std::path::Path;
use syn::spanned::Spanned;
use syn::visit::Visit;
const EDITORS: [&str; 6] = [
    "text_field.rs",
    "text_area.rs",
    "rich_text_field.rs",
    "rich_text_area.rs",
    "code_area.rs",
    "rich_doc_area.rs",
];
fn tokens(source: &str, t: &impl Spanned) -> String {
    let (start, end) = (t.span().start(), t.span().end());
    let offset = |line: usize, column: usize| {
        source
            .split_inclusive('\n')
            .take(line - 1)
            .map(str::len)
            .sum::<usize>()
            + column
    };
    source[offset(start.line, start.column)..offset(end.line, end.column)]
        .split_whitespace()
        .collect()
}
#[derive(Default)]
struct Inventory {
    source: String,
    fields: Vec<(String, String, String)>,
    methods: Vec<(String, String, String)>,
}
impl<'a> Visit<'a> for Inventory {
    fn visit_item_mod(&mut self, m: &'a syn::ItemMod) {
        if m.attrs
            .iter()
            .any(|a| a.path().is_ident("cfg") && tokens(&self.source, a) == "#[cfg(test)]")
        {
            return;
        }
        syn::visit::visit_item_mod(self, m);
    }
    fn visit_item_struct(&mut self, s: &'a syn::ItemStruct) {
        for f in &s.fields {
            if let Some(n) = &f.ident {
                self.fields.push((
                    s.ident.to_string(),
                    n.to_string(),
                    tokens(&self.source, &f.ty),
                ));
            }
        }
    }
    fn visit_item_impl(&mut self, i: &'a syn::ItemImpl) {
        for item in &i.items {
            if let syn::ImplItem::Fn(f) = item {
                self.methods.push((
                    tokens(&self.source, &*i.self_ty),
                    f.sig.ident.to_string(),
                    tokens(&self.source, &f.sig),
                ));
            }
        }
    }
}
fn parse(src: &str) -> Inventory {
    let mut i = Inventory {
        source: src.into(),
        ..Default::default()
    };
    i.visit_file(&syn::parse_file(src).expect("valid Rust"));
    i
}
fn source(file: &str) -> Inventory {
    parse(
        &rda_source::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(file))
            .unwrap(),
    )
}
fn stores(i: &Inventory) -> Vec<String> {
    i.fields
        .iter()
        .filter_map(|(owner, name, ty)| {
            // A compound publication is a consuming immutable projection, like
            // MenuRequest; it copies the one live EditGate only for this delivery.
            // It must never become a field in a persistent owner or a Cell/Signal.
            if ty.contains("FrozenRegionSurfaces") && owner != "FrozenRegionSurfaces" {
                return Some(format!(
                    "retained publication snapshot {owner}.{name}: {ty}"
                ));
            }
            if name != "read_only" {
                return None;
            }
            if matches!(owner.as_str(), "MenuRequest" | "FrozenRegionSurfaces") && ty == "bool" {
                return None;
            }
            if owner == "EditGate" && ty.contains("MaybeSignal<bool>") {
                return None;
            }
            Some(format!("{owner}.{name}: {ty}"))
        })
        .collect()
}
#[test]
fn detector_checks_types_and_ignores_comments_test_helpers_and_request_snapshots() {
    let bad = parse(
        "struct EditGate { read_only: std::cell::Cell<bool> } struct TextField { read_only: bool }",
    );
    assert_eq!(stores(&bad).len(), 2);
    let good = parse("// struct Copy { read_only: bool }\nstruct EditGate { read_only: MaybeSignal<bool> } struct MenuRequest { read_only: bool } #[cfg(test)] mod tests { struct Fixture { read_only: bool } }");
    assert!(stores(&good).is_empty());
    assert!(!parse("struct EditGate { read_only: MaybeSignal<String> }")
        .fields
        .is_empty());
    assert_eq!(
        stores(&parse("struct EditGate { read_only: MaybeSignal<String> }")).len(),
        1
    );
    assert!(stores(&parse("struct FrozenRegionSurfaces { read_only: bool }")).is_empty());
    for bad in [
        "struct FrozenRegionSurfaces { read_only: Cell<bool> }",
        "struct FrozenRegionSurfaces { read_only: MaybeSignal<bool> }",
        "struct RichDocArea { frozen: Option<FrozenRegionSurfaces> }",
        "struct OtherPermission { read_only: bool }",
    ] {
        assert_eq!(stores(&parse(bad)).len(), 1, "{bad}");
    }
}
#[test]
fn read_only_has_one_reactive_store() {
    let mut findings = Vec::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    fn walk(path: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(path).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let i = parse(&rda_source::read_to_string(&p).unwrap());
                out.extend(
                    stores(&i)
                        .into_iter()
                        .map(|s| format!("{}: {s}", p.display())),
                );
            }
        }
    }
    walk(&root, &mut findings);
    findings.sort();
    assert!(
        findings.is_empty(),
        "U4-4 permission copies remain:\n{}",
        findings.join("\n")
    );
    let frozen = source("rich_doc_area/region_source.rs");
    assert!(
        frozen
            .methods
            .iter()
            .any(|(owner, name, signature)| owner == "FrozenRegionSurfaces"
                && name == "publish"
                && signature.contains("fnpublish(self)")),
        "region publication must consume the immutable snapshot in this delivery"
    );
    assert!(
        !frozen
            .methods
            .iter()
            .any(|(owner, name, _)| owner == "FrozenRegionSurfaces"
                && matches!(name.as_str(), "read_only" | "set_read_only")),
        "a frozen AX projection cannot own a permission edit door"
    );
    let gate = source("editor/mod.rs");
    for name in ["read_only", "disabled"] {
        assert!(
            gate.fields
                .iter()
                .any(|(o, n, t)| o == "EditGate" && n == name && t.contains("MaybeSignal<bool>")),
            "EditGate.{name} must store a reactive bool source"
        );
    }
}
#[test]
fn all_six_editors_have_both_signal_doors() {
    let mut findings = Vec::new();
    for file in EDITORS {
        let i = source(file);
        for name in ["read_only", "disabled"] {
            if !i
                .methods
                .iter()
                .any(|(_, n, s)| n == name && s.contains("implInto<MaybeSignal<bool>>"))
            {
                findings.push(format!(
                    "{file}: {name}(impl Into<MaybeSignal<bool>>) is missing"
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "U4-4 editor doors:\n{}",
        findings.join("\n")
    );
}
#[test]
fn default_text_menu_has_no_permission_builder_or_store() {
    let i = source("context_menu.rs");
    assert!(
        !i.fields
            .iter()
            .any(|(o, n, _)| o == "DefaultTextContextMenu" && n == "read_only"),
        "menu must query its host gate"
    );
    assert!(
        !i.methods
            .iter()
            .any(|(o, n, _)| o == "DefaultTextContextMenu" && n == "read_only"),
        "DefaultTextContextMenu::read_only must be tombstoned"
    );
}
