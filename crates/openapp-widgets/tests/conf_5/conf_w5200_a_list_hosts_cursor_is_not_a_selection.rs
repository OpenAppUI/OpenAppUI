//! **w5-200 — a list host's highlighted row is its CURSOR, read through
//! `cursor_signal()`; `selection_signal()` names a committed value.**
//!
//! On sniff 493554debb `Combobox::selection_signal()` and
//! `CommandPalette::selection_signal()` read the host's highlight cell — the
//! row the arrows (and, on the Combobox, the pointer) move — under the doc
//! "Observe the authoritative selection". An app reading "the selection" gets
//! the row under the pointer. w6-05b1 (ruling F3, then ruling (a)) gave the
//! Menu one name for that cell, `cursor_signal()`; this card gives the other
//! two hosts the same name.
//!
//! A CURSOR CELL is what the source itself declares as one: the signal a
//! `RowCursor::from_signal(..)` drives, or the cell an item host hands the
//! runtime through `moves_cursor(&..)`. The sweep names every
//! `pub fn selection_signal(` whose body reads a cursor cell of its own file.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use syn::visit::Visit;

const SRC: &str = "crates/openapp-widgets/src";

/// The cell names `src` declares as cursors: the last field of the first
/// argument of every `RowCursor::from_signal(..)` call and of every
/// `moves_cursor(&..)` call (`highlighted_index.clone()`,
/// `&self.highlighted_index` → `highlighted_index`).
fn cursor_cells(file: &syn::File) -> BTreeSet<String> {
    struct Cells(BTreeSet<String>);
    fn last_field(expr: &syn::Expr) -> Option<String> {
        match expr {
            syn::Expr::Field(f) => match &f.member {
                syn::Member::Named(id) => Some(id.to_string()),
                syn::Member::Unnamed(_) => None,
            },
            syn::Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
            syn::Expr::Reference(r) => last_field(&r.expr),
            syn::Expr::MethodCall(m) if m.method == "clone" => last_field(&m.receiver),
            syn::Expr::Paren(p) => last_field(&p.expr),
            _ => None,
        }
    }
    impl<'ast> Visit<'ast> for Cells {
        fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
            if let syn::Expr::Path(p) = &*call.func {
                let segs: Vec<String> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                let n = segs.len();
                if n >= 2 && segs[n - 2] == "RowCursor" && segs[n - 1] == "from_signal" {
                    if let Some(cell) = call.args.first().and_then(last_field) {
                        self.0.insert(cell);
                    }
                }
            }
            syn::visit::visit_expr_call(self, call);
        }
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "moves_cursor" {
                if let Some(cell) = call.args.first().and_then(last_field) {
                    self.0.insert(cell);
                }
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut cells = Cells(BTreeSet::new());
    cells.visit_file(file);
    cells.0
}

/// Every field name a block reads (`self.body.selected_index` → `body`,
/// `selected_index`).
fn fields_read(block: &syn::Block) -> BTreeSet<String> {
    struct Fields(BTreeSet<String>);
    impl<'ast> Visit<'ast> for Fields {
        fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
            if let syn::Member::Named(id) = &f.member {
                self.0.insert(id.to_string());
            }
            syn::visit::visit_expr_field(self, f);
        }
    }
    let mut fields = Fields(BTreeSet::new());
    fields.visit_block(block);
    fields.0
}

/// `(owner, cell)` for every inherent `pub fn selection_signal(` in `src`
/// whose body reads one of the file's cursor cells.
fn findings(src: &str) -> Vec<(String, String)> {
    let file = syn::parse_file(src).expect("parseable source");
    let cursors = cursor_cells(&file);
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        let Some(owner) = self_ty.path.segments.last().map(|s| s.ident.to_string()) else {
            continue;
        };
        for member in &imp.items {
            let syn::ImplItem::Fn(f) = member else {
                continue;
            };
            if f.sig.ident != "selection_signal" || !matches!(f.vis, syn::Visibility::Public(_)) {
                continue;
            }
            for cell in fields_read(&f.block).intersection(&cursors) {
                out.push((owner.clone(), cell.clone()));
            }
        }
    }
    out
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("readable source dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=detector-witness; mechanism=the cursor-getter detector on synthetic source: a `pub fn selection_signal` reading a RowCursor-driven cell or a moves_cursor cell is named; one reading a committed value, a private one, a trait method and a mention in a comment are not
#[test]
fn the_cursor_getter_detector_names_a_selection_over_a_cursor_cell() {
    let cases: [(&str, &str, usize); 6] = [
        (
            "row cursor cell",
            "struct H; impl H { fn new(hi: Signal<Option<usize>>) -> Self { let c = crate::row_cursor::RowCursor::from_signal(hi.clone(), false); todo!() } pub fn selection_signal(&self) -> R { self.hi.read_only() } }",
            1,
        ),
        (
            "moves_cursor cell through a body",
            "struct H; impl H { fn host(&self) { ctx.item_host().moves_cursor(&self.highlighted_index); } pub fn selection_signal(&self) -> R { self.body.highlighted_index.read_only() } }",
            1,
        ),
        (
            "committed value",
            "struct H; impl H { fn new(hi: Signal<Option<usize>>) { RowCursor::from_signal(hi.clone(), true); } pub fn selection_signal(&self) -> R { self.value.read_only() } }",
            0,
        ),
        (
            "private getter",
            "struct H; impl H { fn host(&self) { x.moves_cursor(&self.hi); } fn selection_signal(&self) -> R { self.hi.read_only() } }",
            0,
        ),
        (
            "trait method",
            "struct H; impl T for H { fn host(&self) { x.moves_cursor(&self.hi); } fn selection_signal(&self) -> R { self.hi.read_only() } }",
            0,
        ),
        (
            "a comment",
            "// impl H { pub fn selection_signal(&self) -> R { self.hi.read_only() } } x.moves_cursor(&self.hi)\nstruct H;",
            0,
        ),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(name, src, want)| {
            let got = findings(src);
            (got.len() != *want).then(|| format!("{name}: {got:?}, want {want} finding(s)"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "[w5-200] the cursor-getter detector:\n{}",
        wrong.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-sweep; mechanism=no openapp-widgets source defines a `pub fn selection_signal(` that reads a cell its own file declares as a cursor (RowCursor::from_signal / moves_cursor) — the highlighted row is read as `cursor_signal()`, a selection names a committed value
#[test]
fn no_list_host_names_its_cursor_a_selection() {
    let mut files = Vec::new();
    rs_files(&root().join(SRC), &mut files);
    files.sort();
    let mut cursor_files = 0;
    let mut found = Vec::new();
    for path in &files {
        let src = std::fs::read_to_string(path).expect("source");
        let Ok(file) = syn::parse_file(&src) else {
            continue;
        };
        if !cursor_cells(&file).is_empty() {
            cursor_files += 1;
        }
        let rel = path
            .strip_prefix(root())
            .unwrap_or(path)
            .display()
            .to_string();
        for (owner, cell) in findings(&src) {
            found.push(format!("{rel}: `{owner}::selection_signal()` reads the cursor cell `{cell}` — read it as `cursor_signal()`"));
        }
    }
    assert!(cursor_files >= 4, "precondition: the sweep sees the list hosts' cursor cells (Menu, Dropdown, Combobox, CommandPalette); saw {cursor_files} file(s)");
    assert!(
        found.is_empty(),
        "[w5-200] a list host names its highlighted row a selection ({} site(s)):\n{}",
        found.len(),
        found.join("\n")
    );
}

/// The names of the methods `src` defines in its inherent `impl <owner>` blocks.
fn inherent_methods(src: &str, owner: &str) -> Vec<String> {
    let file = syn::parse_file(src).expect("parseable source");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        if self_ty
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .as_deref()
            != Some(owner)
        {
            continue;
        }
        for member in &imp.items {
            if let syn::ImplItem::Fn(f) = member {
                out.push(f.sig.ident.to_string());
            }
        }
    }
    out
}

fn assert_cursor_signal(file: &str, owner: &str) {
    let src = std::fs::read_to_string(root().join(file)).expect("host source");
    let methods = inherent_methods(&src, owner);
    assert!(
        !methods.is_empty(),
        "precondition: the detector sees {owner}'s inherent methods in {file}"
    );
    assert!(
        methods.iter().any(|m| m == "cursor_signal"),
        "[w5-200] {owner} reads its highlighted row as `cursor_signal`; methods: {methods:?}"
    );
    assert!(
        !methods.iter().any(|m| m == "selection_signal"),
        "[w5-200] {owner} still defines `selection_signal` over its highlighted row"
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=Combobox reads its highlighted row as `cursor_signal()`; `selection_signal` is gone
#[test]
fn the_combobox_reads_its_highlight_as_cursor_signal() {
    assert_cursor_signal("crates/openapp-widgets/src/combobox.rs", "Combobox");
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=CommandPalette reads its highlighted row as `cursor_signal()`; `selection_signal` is gone
#[test]
fn the_command_palette_reads_its_highlight_as_cursor_signal() {
    assert_cursor_signal(
        "crates/openapp-widgets/src/command_palette.rs",
        "CommandPalette",
    );
}

// ── The widening (coordinator ruling, 2026-10-09): ONE name per host for the
// cursor, whatever the other name was. On 493554debb Combobox carried a
// `#[doc(hidden)]` `highlighted_index_signal()` twin over the same cell as its
// getter, and Dropdown read its cursor as `highlighted_index_signal()`.

/// Does `block` call `.read_only()` on an expression that reads one of `cells`?
fn reads_cell_read_only(block: &syn::Block, cells: &BTreeSet<String>) -> Option<String> {
    struct ReadOnly<'c> {
        cells: &'c BTreeSet<String>,
        hit: Option<String>,
    }
    impl<'ast> Visit<'ast> for ReadOnly<'_> {
        fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
            if call.method == "read_only" {
                if let syn::Expr::Field(f) = &*call.receiver {
                    if let syn::Member::Named(id) = &f.member {
                        if self.cells.contains(&id.to_string()) {
                            self.hit = Some(id.to_string());
                        }
                    }
                }
            }
            syn::visit::visit_expr_method_call(self, call);
        }
    }
    let mut v = ReadOnly { cells, hit: None };
    v.visit_block(block);
    v.hit
}

/// `(owner, getter, cell)` for every inherent `pub fn` in `src` other than
/// `cursor_signal` that hands out a read-only view of one of the file's
/// cursor cells.
fn other_cursor_getters(src: &str) -> Vec<(String, String, String)> {
    let file = syn::parse_file(src).expect("parseable source");
    let cursors = cursor_cells(&file);
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(self_ty) = &*imp.self_ty else {
            continue;
        };
        let Some(owner) = self_ty.path.segments.last().map(|s| s.ident.to_string()) else {
            continue;
        };
        for member in &imp.items {
            let syn::ImplItem::Fn(f) = member else {
                continue;
            };
            if f.sig.ident == "cursor_signal" || !matches!(f.vis, syn::Visibility::Public(_)) {
                continue;
            }
            if let Some(cell) = reads_cell_read_only(&f.block, &cursors) {
                out.push((owner.clone(), f.sig.ident.to_string(), cell));
            }
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=detector-witness; mechanism=the other-name detector on synthetic source: a pub getter handing out `.read_only()` of a cursor cell under any name but `cursor_signal` is named; `cursor_signal` itself, a writer cloning the cell, a getter over a non-cursor cell and a private getter are not
#[test]
fn the_other_name_detector_names_a_second_getter_over_the_cursor() {
    let host = "fn host(&self) { x.moves_cursor(&self.hi); }";
    let cases: [(&str, String, usize); 5] = [
        ("twin", format!("struct H; impl H {{ {host} pub fn highlighted_index_signal(&self) -> R {{ self.hi.read_only() }} }}"), 1),
        ("cursor_signal", format!("struct H; impl H {{ {host} pub fn cursor_signal(&self) -> R {{ self.hi.read_only() }} }}"), 0),
        ("writer", format!("struct H; impl H {{ {host} pub fn hi_writer_for_test(&self) -> W {{ let c = self.hi.clone(); move |v| c.set(v) }} }}"), 0),
        ("other cell", format!("struct H; impl H {{ {host} pub fn value_signal(&self) -> R {{ self.value.read_only() }} }}"), 0),
        ("private", format!("struct H; impl H {{ {host} fn hi_signal(&self) -> R {{ self.hi.read_only() }} }}"), 0),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(name, src, want)| {
            let got = other_cursor_getters(src);
            (got.len() != *want).then(|| format!("{name}: {got:?}, want {want} finding(s)"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "[w5-200] the other-name detector:\n{}",
        wrong.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-sweep; mechanism=every pub getter over a list host's cursor cell (RowCursor::from_signal / moves_cursor in its own file) is named `cursor_signal` — no second name, no host-specific name
#[test]
fn every_getter_over_a_list_hosts_cursor_is_cursor_signal() {
    let mut files = Vec::new();
    rs_files(&root().join(SRC), &mut files);
    files.sort();
    let mut found = Vec::new();
    for path in &files {
        let src = std::fs::read_to_string(path).expect("source");
        if syn::parse_file(&src).is_err() {
            continue;
        }
        let rel = path
            .strip_prefix(root())
            .unwrap_or(path)
            .display()
            .to_string();
        for (owner, getter, cell) in other_cursor_getters(&src) {
            found.push(format!("{rel}: `{owner}::{getter}()` hands out the cursor cell `{cell}` — the one name is `cursor_signal()`"));
        }
    }
    assert!(
        found.is_empty(),
        "[w5-200] a list host reads its cursor under another name ({} site(s)):\n{}",
        found.len(),
        found.join("\n")
    );
}

fn assert_no_getter(file: &str, owner: &str, gone: &str) {
    let src = std::fs::read_to_string(root().join(file)).expect("host source");
    let methods = inherent_methods(&src, owner);
    assert!(
        !methods.is_empty(),
        "precondition: the detector sees {owner}'s inherent methods in {file}"
    );
    assert!(
        methods.iter().any(|m| m == "cursor_signal"),
        "[w5-200] {owner} reads its highlighted row as `cursor_signal`; methods: {methods:?}"
    );
    assert!(
        !methods.iter().any(|m| m == gone),
        "[w5-200] {owner} still defines `{gone}` over its highlighted row"
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=Combobox's doc-hidden `highlighted_index_signal` twin of `cursor_signal` is gone
#[test]
fn the_combobox_has_one_getter_for_its_cursor() {
    assert_no_getter(
        "crates/openapp-widgets/src/combobox.rs",
        "Combobox",
        "highlighted_index_signal",
    );
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L2; kind=source-presence-arm; mechanism=Dropdown reads its highlighted row as `cursor_signal()`; `highlighted_index_signal` is gone
#[test]
fn the_dropdown_reads_its_highlight_as_cursor_signal() {
    assert_no_getter(
        "crates/openapp-widgets/src/dropdown.rs",
        "Dropdown",
        "highlighted_index_signal",
    );
}
