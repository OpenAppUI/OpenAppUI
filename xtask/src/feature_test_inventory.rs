//! Cargo-target test inventory with file/module cfg ancestry and literal path resolution.
use proc_macro2::{Delimiter, TokenTree};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use syn::{punctuated::Punctuated, Attribute, Item, Meta, Token};

fn terms(meta: &syn::MetaList) -> Result<Vec<Meta>, String> {
    meta.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
        .map(|v| v.into_iter().collect())
        .map_err(|e| e.to_string())
}
fn name(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}
pub(crate) fn expression(meta: &Meta) -> Result<Value, String> {
    match meta {
        Meta::Path(path) => Ok(json!({"flag": name(path)})),
        Meta::NameValue(value) => {
            let syn::Expr::Lit(value_expr) = &value.value else {
                return Err("nonliteral cfg value".into());
            };
            let syn::Lit::Str(text) = &value_expr.lit else {
                return Err("non-string cfg value".into());
            };
            Ok(json!({"eq": [name(&value.path), text.value()]}))
        }
        Meta::List(list) => {
            let op = name(&list.path);
            let values = terms(list)?
                .iter()
                .map(expression)
                .collect::<Result<Vec<_>, _>>()?;
            match op.as_str() {
                "all" | "any" => Ok(json!({op: values})),
                "not" if values.len() == 1 => Ok(json!({"not": values[0]})),
                _ => Err(format!("unsupported cfg predicate {op}")),
            }
        }
    }
}
fn truth() -> Value {
    json!({"all": []})
}
fn feature_gated(value: &Value) -> bool {
    value
        .get("eq")
        .and_then(Value::as_array)
        .is_some_and(|x| x[0] == "feature")
        || value
            .as_array()
            .is_some_and(|a| a.iter().any(feature_gated))
        || value
            .as_object()
            .is_some_and(|m| m.values().any(feature_gated))
}
#[derive(Default)]
struct Attributes {
    cfg: Vec<Value>,
    tests: Vec<Value>,
    ignored: Vec<Value>,
    path: Option<String>,
}
fn attribute(meta: &Meta, condition: Value, info: &mut Attributes) -> Result<(), String> {
    let path = meta.path();
    if path.is_ident("cfg") {
        let Meta::List(list) = meta else {
            return Err("malformed cfg".into());
        };
        let values = terms(list)?;
        if values.len() != 1 {
            return Err("cfg requires one predicate".into());
        }
        info.cfg
            .push(json!({"any": [{"not": condition}, expression(&values[0])?]}));
    } else if path.is_ident("cfg_attr") {
        let Meta::List(list) = meta else {
            return Err("malformed cfg_attr".into());
        };
        let values = terms(list)?;
        let Some((first, rest)) = values.split_first() else {
            return Err("empty cfg_attr".into());
        };
        for nested in rest {
            attribute(
                nested,
                json!({"all": [condition, expression(first)?]}),
                info,
            )?;
        }
    } else if path.segments.last().is_some_and(|s| s.ident == "test") {
        info.tests.push(condition);
    } else if path.is_ident("ignore") {
        info.ignored.push(condition);
    } else if path.is_ident("path") {
        if condition != truth() {
            return Err("conditional module paths require explicit inventory support".into());
        }
        let Meta::NameValue(value) = meta else {
            return Err("malformed path attribute".into());
        };
        let syn::Expr::Lit(expr) = &value.value else {
            return Err("nonliteral module path".into());
        };
        let syn::Lit::Str(text) = &expr.lit else {
            return Err("non-string module path".into());
        };
        info.path = Some(text.value());
    }
    Ok(())
}
fn attributes(attrs: &[Attribute]) -> Result<Attributes, String> {
    let mut info = Attributes::default();
    for attr in attrs {
        attribute(&attr.meta, truth(), &mut info)?;
    }
    Ok(info)
}
fn has_test_marker(stream: proc_macro2::TokenStream) -> bool {
    let tokens: Vec<_> = stream.into_iter().collect();
    for pair in tokens.windows(2) {
        if matches!(&pair[0], TokenTree::Punct(p) if p.as_char() == '#') {
            if let TokenTree::Group(group) = &pair[1] {
                if group.delimiter() == Delimiter::Bracket {
                    if let Ok(meta) = syn::parse2::<Meta>(group.stream()) {
                        let mut info = Attributes::default();
                        if attribute(&meta, truth(), &mut info).is_ok() && !info.tests.is_empty() {
                            return true;
                        }
                    }
                }
            }
        }
    }
    tokens.into_iter().any(|token| match token {
        TokenTree::Group(group) => has_test_marker(group.stream()),
        _ => false,
    })
}

#[derive(Clone, Copy)]
struct ModuleDirectory<'a> {
    ordinary: &'a Path,
    attribute: &'a Path,
}

// Three-valued reduction with a fixed test flag. Exclusion must require
// test=false to be impossible and test=true to remain possible. Always-dead
// paths, unknown conditions and unenrolled files stay covered by audits.
fn cfg_truth(value: &Value, test_enabled: bool) -> Option<bool> {
    if let Some(flag) = value.get("flag").and_then(Value::as_str) {
        return (flag == "test").then_some(test_enabled);
    }
    if let Some(inner) = value.get("not") {
        return cfg_truth(inner, test_enabled).map(|v| !v);
    }
    for (key, identity, decisive) in [("all", true, false), ("any", false, true)] {
        if let Some(values) = value.get(key).and_then(Value::as_array) {
            let mut unknown = false;
            for value in values {
                match cfg_truth(value, test_enabled) {
                    Some(v) if v == decisive => return Some(decisive),
                    Some(_) => {}
                    None => unknown = true,
                }
            }
            return (!unknown).then_some(identity);
        }
    }
    None
}

/// Whether these compiler cfg attributes prove an item needs a test build.
/// Unknown features/platforms and always-dead items remain in source audits.
/// This shares the target/module walker's three-valued cfg semantics; bare
/// built-in test functions can additionally be excluded by their item kind.
pub fn test_only_attributes(attrs: &[Attribute]) -> Result<bool, String> {
    let info = attributes(attrs)?;
    Ok(info
        .cfg
        .iter()
        .any(|value| cfg_truth(value, false) == Some(false))
        && !info
            .cfg
            .iter()
            .any(|value| cfg_truth(value, true) == Some(false)))
}

struct Walker<'a> {
    root: &'a Path,
    package: &'a str,
    target: &'a Value,
    rows: &'a mut Vec<Value>,
    sources: &'a mut BTreeSet<PathBuf>,
    production_sources: &'a mut BTreeSet<PathBuf>,
    stack: Vec<PathBuf>,
    test_macros: BTreeSet<String>,
}
/// The source without what is inside the braces of its items, except modules and
/// macro calls.
///
/// The inventory reads attributes, `mod` items, item macros and the names of test
/// functions, never a function's body, and parsing bodies is nearly all of its time.
fn without_bodies(source: &crate::walk::Lexed) -> String {
    let (text, code) = (source.original(), source.code());
    let mut out = String::new();
    // The end of the part already dealt with, and the start of the current item's text.
    let (mut copied, mut item) = (0, 0);
    // Open braces inside the group being left out, or kept whole when it is a macro's.
    let (mut depth, mut kept) = (0_usize, false);
    // Open parentheses and brackets of the current item, outside any such group.
    let mut nested = 0_usize;
    for (at, byte) in code.bytes().enumerate() {
        match byte {
            b'{' if depth > 0 => depth += 1,
            b'{' if opens_module(&code[item..at]) => item = at + 1,
            b'{' => {
                depth = 1;
                kept = opens_macro(&code[item..at]);
                if !kept {
                    out.push_str(&text[copied..=at]);
                }
            }
            b'}' if depth > 1 => depth -= 1,
            b'}' => {
                if depth == 1 && !kept {
                    copied = at;
                }
                depth = 0;
                if nested == 0 {
                    item = at + 1;
                }
            }
            b'(' | b'[' if depth == 0 => nested += 1,
            b')' | b']' if depth == 0 => nested = nested.saturating_sub(1),
            b';' if depth == 0 && nested == 0 => item = at + 1,
            _ => {}
        }
    }
    out.push_str(&text[copied..]);
    out
}
/// Whether the code before a brace ends in `mod name`.
fn opens_module(code: &str) -> bool {
    let mut words = code.split_whitespace().rev();
    words.next().is_some() && words.next() == Some("mod")
}
/// Whether the item before a brace may be a macro call or a `macro_rules!`. A `!`
/// that is something else only keeps a body that could have been left out.
fn opens_macro(code: &str) -> bool {
    code.match_indices('!')
        .any(|(at, _)| !code[..at].trim_end().ends_with('#'))
}
impl Walker<'_> {
    fn emit(&mut self, source: &Path, test: &str, cfg: &[Value], ignored: &[Value], kind: &str) {
        let requires = json!({"all": cfg});
        if !feature_gated(&requires) {
            return;
        }
        self.rows.push(json!({"package": self.package, "target": self.target["name"],
            "target_kind": self.target["kind"], "source": source.strip_prefix(self.root).unwrap_or(source).to_string_lossy().replace('\\', "/"),
            "test": test, "requires": requires, "ignored_when": {"any": ignored}, "kind": kind}));
    }
    fn file(
        &mut self,
        file: &Path,
        directory: &Path,
        prefix: &str,
        cfg: &[Value],
        ignored: &[Value],
    ) -> Result<(), String> {
        if std::fs::symlink_metadata(file)
            .map_err(|error| format!("{}: {error}", file.display()))?
            .file_type()
            .is_symlink()
        {
            return Err(format!("source symlink: {}", file.display()));
        }
        let file = file
            .canonicalize()
            .map_err(|e| format!("{}: {e}", file.display()))?;
        if !file.starts_with(self.root) {
            return Err(format!("source outside workspace: {}", file.display()));
        }
        if self.stack.contains(&file) {
            return Err(format!("module cycle at {}", file.display()));
        }
        self.stack.push(file.clone());
        self.sources.insert(file.clone());
        let input = crate::walk::read_source(&file).map_err(|e| e.to_string())?;
        let parsed = syn::parse_file(&without_bodies(&input))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        let info = attributes(&parsed.attrs)?;
        let mut needs = cfg.to_vec();
        needs.extend(info.cfg);
        let proven_test_only = needs
            .iter()
            .any(|value| cfg_truth(value, false) == Some(false))
            && needs
                .iter()
                .all(|value| cfg_truth(value, true) != Some(false));
        if !proven_test_only {
            self.production_sources.insert(file.clone());
        }
        let mut ignores = ignored.to_vec();
        ignores.extend(info.ignored);
        let result = self.items(
            &parsed.items,
            &file,
            ModuleDirectory {
                ordinary: directory,
                attribute: file.parent().unwrap(),
            },
            prefix,
            &needs,
            &ignores,
        );
        self.stack.pop();
        result
    }
    fn items(
        &mut self,
        items: &[Item],
        source: &Path,
        directory: ModuleDirectory<'_>,
        prefix: &str,
        cfg: &[Value],
        ignored: &[Value],
    ) -> Result<(), String> {
        for item in items {
            match item {
                Item::Fn(function) => {
                    let info = attributes(&function.attrs)?;
                    if info.tests.is_empty() {
                        continue;
                    }
                    let mut needs = cfg.to_vec();
                    needs.extend(info.cfg);
                    needs.push(json!({"any": info.tests}));
                    let mut ignores = ignored.to_vec();
                    ignores.extend(info.ignored);
                    self.emit(
                        source,
                        &format!("{prefix}{}", function.sig.ident),
                        &needs,
                        &ignores,
                        "function",
                    );
                }
                Item::Mod(module) => {
                    let info = attributes(&module.attrs)?;
                    let mut needs = cfg.to_vec();
                    needs.extend(info.cfg);
                    let mut ignores = ignored.to_vec();
                    ignores.extend(info.ignored);
                    let next = format!("{prefix}{}::", module.ident);
                    if let Some((_, children)) = &module.content {
                        // Inline #[path] chooses the module directory itself.
                        let child_directory = info.path.as_ref().map_or_else(
                            || directory.ordinary.join(module.ident.to_string()),
                            |path| directory.attribute.join(path),
                        );
                        self.items(
                            children,
                            source,
                            ModuleDirectory {
                                ordinary: &child_directory,
                                attribute: &child_directory,
                            },
                            &next,
                            &needs,
                            &ignores,
                        )?;
                    } else {
                        let explicit = info.path.is_some();
                        let path = if let Some(path) = info.path {
                            directory.attribute.join(path)
                        } else {
                            let flat = directory.ordinary.join(format!("{}.rs", module.ident));
                            let nested = directory
                                .ordinary
                                .join(module.ident.to_string())
                                .join("mod.rs");
                            if flat.exists() && nested.exists() {
                                return Err(format!(
                                    "ambiguous module {}: {} and {}",
                                    module.ident,
                                    flat.display(),
                                    nested.display()
                                ));
                            }
                            if flat.exists() {
                                flat
                            } else {
                                nested
                            }
                        };
                        // rustc treats every #[path] file like mod.rs: its
                        // child modules are siblings, without a filename stem.
                        let child_directory =
                            if explicit || path.file_name().is_some_and(|x| x == "mod.rs") {
                                path.parent().unwrap().to_owned()
                            } else {
                                path.parent().unwrap().join(path.file_stem().unwrap())
                            };
                        self.file(&path, &child_directory, &next, &needs, &ignores)?;
                    }
                }
                Item::Macro(item) if item.mac.path.is_ident("macro_rules") => {
                    if has_test_marker(item.mac.tokens.clone()) {
                        if let Some(ident) = &item.ident {
                            self.test_macros.insert(ident.to_string());
                        }
                    }
                }
                Item::Macro(item) => {
                    let info = attributes(&item.attrs)?;
                    let mut needs = cfg.to_vec();
                    needs.extend(info.cfg);
                    if item.mac.path.is_ident("include") {
                        if let Ok(path) = syn::parse2::<syn::LitStr>(item.mac.tokens.clone()) {
                            self.file(
                                &source.parent().unwrap().join(path.value()),
                                directory.ordinary,
                                prefix,
                                &needs,
                                ignored,
                            )?;
                            continue;
                        }
                    }
                    // proptest's strategy syntax is not a Rust function signature;
                    // retain its #[test]/#[cfg] attributes and literal fn identity.
                    let before = self.rows.len();
                    self.macro_tests(item.mac.tokens.clone(), source, prefix, &needs, ignored)?;
                    let generator = item.mac.path.segments.last().is_some_and(|segment| {
                        self.test_macros.contains(&segment.ident.to_string())
                    });
                    if self.rows.len() == before
                        && generator
                        && feature_gated(&json!({"all": needs}))
                    {
                        self.emit(source, prefix, &needs, ignored, "generated-module");
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn macro_tests(
        &mut self,
        stream: proc_macro2::TokenStream,
        source: &Path,
        prefix: &str,
        cfg: &[Value],
        ignored: &[Value],
    ) -> Result<(), String> {
        let tokens: Vec<_> = stream.into_iter().collect();
        let mut index = 0;
        let mut info = Attributes::default();
        while index < tokens.len() {
            if matches!(&tokens[index], TokenTree::Punct(p) if p.as_char() == '#') {
                if let Some(TokenTree::Group(group)) = tokens.get(index + 1) {
                    if group.delimiter() == Delimiter::Bracket {
                        let meta =
                            syn::parse2::<Meta>(group.stream()).map_err(|e| e.to_string())?;
                        attribute(&meta, truth(), &mut info)?;
                        index += 2;
                        continue;
                    }
                }
            }
            if matches!(&tokens[index], TokenTree::Ident(i) if i == "fn") {
                if let Some(TokenTree::Ident(ident)) = tokens.get(index + 1) {
                    if !info.tests.is_empty() {
                        let mut needs = cfg.to_vec();
                        needs.extend(info.cfg.clone());
                        needs.push(json!({"any": info.tests}));
                        let mut ignores = ignored.to_vec();
                        ignores.extend(info.ignored.clone());
                        self.emit(
                            source,
                            &format!("{prefix}{ident}"),
                            &needs,
                            &ignores,
                            "function",
                        );
                    }
                }
                info = Attributes::default();
                // Never inventory fixture code quoted inside a test's body.
                while index < tokens.len()
                    && !matches!(&tokens[index], TokenTree::Group(g) if g.delimiter() == Delimiter::Brace)
                {
                    index += 1;
                }
            } else if let TokenTree::Group(group) = &tokens[index] {
                self.macro_tests(group.stream(), source, prefix, cfg, ignored)?;
            }
            index += 1;
        }
        Ok(())
    }
}

/// Inventory feature-gated tests from the common Cargo snapshot.
pub fn inventory(metadata: &Value, root: &Path) -> Result<Value, String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let mut rows = Vec::new();
    let mut sources = BTreeSet::new();
    let mut production_sources = BTreeSet::new();
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("workspace members missing")?;
    for package in metadata["packages"].as_array().ok_or("packages missing")? {
        if !members.contains(&package["id"]) {
            continue;
        }
        for target in package["targets"].as_array().ok_or("targets missing")? {
            if target["test"] != true {
                continue;
            }
            let source = PathBuf::from(target["src_path"].as_str().ok_or("target source missing")?);
            let required: Vec<_> = target["required-features"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| json!({"eq": ["feature", f]}))
                .collect();
            let mut walker = Walker {
                root: &root,
                package: package["name"].as_str().ok_or("package name missing")?,
                target,
                rows: &mut rows,
                sources: &mut sources,
                production_sources: &mut production_sources,
                stack: Vec::new(),
                test_macros: BTreeSet::new(),
            };
            walker.file(&source, source.parent().unwrap(), "", &required, &[])?;
            if !required.is_empty() {
                let source = source.canonicalize().map_err(|error| error.to_string())?;
                walker.emit(&source, "", &required, &[], "target");
            }
        }
    }
    rows.sort_by_key(Value::to_string);
    rows.dedup();
    Ok(json!({"sites": rows}))
}

/// Resolve one target's source/module/include graph with the same ancestry and
/// literal-path rules as feature-world inventory.
pub fn target_sources(root: &Path, target: &Value) -> Result<Vec<PathBuf>, String> {
    let source = PathBuf::from(target["src_path"].as_str().ok_or("target source missing")?);
    module_sources(root, &source)
}

/// Resolve a source entry point's module graph without manufacturing Cargo
/// target metadata in each caller. Cargo target discovery delegates here.
pub fn module_sources(root: &Path, source: &Path) -> Result<Vec<PathBuf>, String> {
    Ok(source_graph(root, source)?.0.into_iter().collect())
}
/// Files whose every compiler-declared path is provably test-only. Unknown
/// features/platform predicates and mixed production/test paths remain covered.
/// Callers retain unenrolled files too; this is not an orphan-file exemption.
pub fn test_only_module_sources(root: &Path, source: &Path) -> Result<Vec<PathBuf>, String> {
    let (all, production) = source_graph(root, source)?;
    Ok(all.difference(&production).cloned().collect())
}
/// Files proven test-only across every non-test Cargo target in the workspace.
/// A file used by a binary, example, build script or library in production stays
/// audited even when another target reaches it only through `cfg(test)`.
/// Files outside the declared target graphs are never exempted.
pub fn test_only_workspace_sources(
    workspace: &crate::roster::Workspace,
) -> Result<Vec<PathBuf>, String> {
    test_only_sources_from_targets(
        &workspace.root,
        workspace
            .members
            .iter()
            .flat_map(|member| member.targets.iter()),
    )
}
fn test_only_sources_from_targets<'a>(
    root: &Path,
    targets: impl Iterator<Item = &'a Value>,
) -> Result<Vec<PathBuf>, String> {
    let mut all = BTreeSet::new();
    let mut production = BTreeSet::new();
    for target in targets {
        let kinds = target["kind"].as_array().ok_or("target kinds missing")?;
        if kinds.iter().any(|kind| kind == "test" || kind == "bench") {
            continue;
        }
        let source = PathBuf::from(target["src_path"].as_str().ok_or("target source missing")?);
        let (target_all, target_production) = source_graph(root, &source)?;
        all.extend(target_all);
        production.extend(target_production);
    }
    Ok(all.difference(&production).cloned().collect())
}
fn source_graph(
    root: &Path,
    source: &Path,
) -> Result<(BTreeSet<PathBuf>, BTreeSet<PathBuf>), String> {
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let target = json!({"src_path":source,"name":"source-graph","kind":[]});
    let mut rows = Vec::new();
    let mut sources = BTreeSet::new();
    let mut production_sources = BTreeSet::new();
    let mut walker = Walker {
        root: &root,
        package: "source-graph",
        target: &target,
        rows: &mut rows,
        sources: &mut sources,
        production_sources: &mut production_sources,
        stack: Vec::new(),
        test_macros: BTreeSet::new(),
    };
    walker.file(
        source,
        source.parent().ok_or("target without source parent")?,
        "",
        &[],
        &[],
    )?;
    Ok((sources, production_sources))
}

#[cfg(test)]
mod module_path_tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!(
                "openapp-module-path-{}-{nonce}",
                std::process::id()
            )))
        }
        fn write(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        fn sources(&self) -> Result<Vec<PathBuf>, String> {
            module_sources(&self.0, &self.0.join("lib.rs"))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn explicit_paths_follow_rustc_sibling_and_inline_directory_rules() {
        let f = Fixture::new();
        f.write(
            "lib.rs",
            r#"mod normal; #[path="renamed.rs"] mod renamed;
            mod inline { #[path="alternate.rs"] mod alternate; }
            #[path="custom"] mod custom { mod leaf; }"#,
        );
        f.write(
            "normal.rs",
            r#"mod child; mod inner { #[path="leaf.rs"] mod leaf; }"#,
        );
        f.write("normal/child.rs", "");
        f.write("normal/inner/leaf.rs", "");
        f.write(
            "renamed.rs",
            r#"mod sibling; mod inner { #[path="leaf.rs"] mod leaf; }"#,
        );
        f.write("sibling.rs", "");
        f.write("inner/leaf.rs", "");
        f.write("inline/alternate.rs", "mod sibling;");
        f.write("inline/sibling.rs", "");
        f.write("custom/leaf.rs", "");
        let actual = f
            .sources()
            .unwrap()
            .into_iter()
            .map(|p| {
                p.strip_prefix(f.0.canonicalize().unwrap())
                    .unwrap()
                    .to_owned()
            })
            .collect::<BTreeSet<_>>();
        let expected = [
            "lib.rs",
            "normal.rs",
            "normal/child.rs",
            "normal/inner/leaf.rs",
            "renamed.rs",
            "sibling.rs",
            "inner/leaf.rs",
            "inline/alternate.rs",
            "inline/sibling.rs",
            "custom/leaf.rs",
        ]
        .into_iter()
        .map(PathBuf::from)
        .collect::<BTreeSet<_>>();
        assert_eq!(
            actual, expected,
            "one common graph must retain every actual module"
        );
    }
    #[test]
    fn an_inventory_reads_the_items_and_not_their_bodies() {
        for (text, expected) in [
            ("fn f() { if a { b } }\nmod x;", "fn f() {}\nmod x;"),
            ("struct S { a: u8 } mod x;", "struct S {} mod x;"),
            (
                "#[cfg(test)] mod a { fn f() { 1 } mod b\n{ mod c; } } mod d;",
                "#[cfg(test)] mod a { fn f() {} mod b\n{ mod c; } } mod d;",
            ),
            ("use a::{b, c}; mod x;", "use a::{}; mod x;"),
            (
                "proptest! { #[test] fn f() { 1 } } fn g() { 1 }",
                "proptest! { #[test] fn f() { 1 } } fn g() {}",
            ),
            (
                "macro_rules! m { () => { #[test] fn f() {} } } fn g() { 1 }",
                "macro_rules! m { () => { #[test] fn f() {} } } fn g() {}",
            ),
            (
                "#![allow(dead_code)] thread_local! { static A: u8 = { 1 }; }",
                "#![allow(dead_code)] thread_local! { static A: u8 = { 1 }; }",
            ),
            (
                "fn f(a: [u8; 2]) { mod_x; } mod x;",
                "fn f(a: [u8; 2]) {} mod x;",
            ),
            (
                "cases!(#[test] fn f() { 1 }, { 2 }); fn g() { 1 }",
                "cases!(#[test] fn f() { 1 }, { 2 }); fn g() {}",
            ),
            (
                "const A: &str = \"{ mod \"; // {\n#[path = \"{.rs\"] mod x;",
                "const A: &str = \"{ mod \"; // {\n#[path = \"{.rs\"] mod x;",
            ),
        ] {
            assert_eq!(without_bodies(&crate::walk::lex(text).unwrap()), expected);
        }
        // A gate holds for the files below it, and a file can gate itself.
        let f = Fixture::new();
        f.write(
            "lib.rs",
            "fn body() { 1 } #[cfg(test)] mod gated; mod leaf; mod own_gate;",
        );
        f.write("gated.rs", "impl S { fn f() {} } mod below;");
        f.write("gated/below.rs", "fn leaf() {}");
        f.write("leaf.rs", "mod inline { fn leaf() {} }");
        f.write("own_gate.rs", "#![cfg(test)]\nfn leaf() {}");
        let excluded = test_only_module_sources(&f.0, &f.0.join("lib.rs")).unwrap();
        let root = f.0.canonicalize().unwrap();
        assert_eq!(
            excluded,
            ["gated/below.rs", "gated.rs", "own_gate.rs"].map(|path| root.join(path))
        );
        assert_eq!(f.sources().unwrap().len(), 5);
    }
    #[test]
    fn missing_and_ambiguous_modules_fail_with_the_actual_path() {
        let f = Fixture::new();
        f.write("lib.rs", r#"#[path="absent.rs"] mod missing;"#);
        let error = f.sources().unwrap_err();
        assert!(error.contains("absent.rs"), "{error}");
        f.write("lib.rs", "mod duplicate;");
        f.write("duplicate.rs", "");
        f.write("duplicate/mod.rs", "");
        let error = f.sources().unwrap_err();
        assert!(error.contains("ambiguous module duplicate"), "{error}");
    }
    #[test]
    fn explicit_paths_do_not_bypass_cycle_or_workspace_boundary_checks() {
        let f = Fixture::new();
        f.write("lib.rs", r#"#[path="lib.rs"] mod cycle;"#);
        let error = f.sources().unwrap_err();
        assert!(error.contains("module cycle"), "{error}");
        f.write("lib.rs", r#"#[path=".."] mod outside;"#);
        let error = f.sources().unwrap_err();
        assert!(error.contains("source outside workspace"), "{error}");
    }
    #[test]
    fn inline_cfg_scope_uses_the_same_conservative_test_truth_as_target_paths() {
        for (cfg, expected) in [
            ("#[cfg(test)]", true),
            ("#[cfg(all(test,feature=\"extra\"))]", true),
            ("#[cfg(any(test,feature=\"extra\"))]", false),
            ("#[cfg(not(test))]", false),
            ("#[cfg(any())]", false),
            ("#[cfg(all(test,not(test)))]", false),
            ("#[cfg_attr(not(test),cfg(any()))]", true),
            ("#[cfg_attr(test,cfg(any()))]", false),
            ("#[cfg_attr(feature=\"extra\",cfg(test))]", false),
            ("", false),
        ] {
            let item = syn::parse_str::<syn::ItemMod>(&format!("{cfg} mod probe {{}} ")).unwrap();
            assert_eq!(
                test_only_attributes(&item.attrs).unwrap(),
                expected,
                "{cfg}"
            );
        }
    }
    #[test]
    fn another_production_target_keeps_a_library_test_fixture_in_the_audit() {
        let f = Fixture::new();
        f.write(
            "lib.rs",
            r#"#[cfg(test)] mod shared; #[cfg(test)] mod only;"#,
        );
        f.write("bin.rs", "mod shared;");
        f.write("shared.rs", "");
        f.write("only.rs", "");
        f.write("integration.rs", "mod only;");
        let targets = [
            json!({"kind":["lib"],"src_path":f.0.join("lib.rs")}),
            json!({"kind":["bin"],"src_path":f.0.join("bin.rs")}),
            json!({"kind":["test"],"src_path":f.0.join("integration.rs")}),
        ];
        let excluded = test_only_sources_from_targets(&f.0, targets.iter()).unwrap();
        assert_eq!(excluded,vec![f.0.join("only.rs").canonicalize().unwrap()],
            "a production binary retains shared.rs; integration-only use does not turn only.rs into shipping code");
    }
    #[test]
    fn only_all_test_guarded_file_paths_leave_the_production_census() {
        let f = Fixture::new();
        f.write(
            "lib.rs",
            r#"
            #[cfg(test)] mod test_only;
            #[cfg(all(test,feature="pdf"))] mod test_and_feature;
            #[cfg(any(test,feature="pdf"))] mod test_or_feature;
            #[cfg(test)] #[path="mixed.rs"] mod mixed_test;
            #[cfg(feature="other")] #[path="mixed.rs"] mod mixed_production;
            mod inner_test;
            #[cfg_attr(test,cfg(feature="conditional"))] mod conditional;
            #[cfg(not(test))] mod ordinary;
            #[cfg(any())] mod never;
            #[cfg(all(test,not(test)))] mod impossible_test;
        "#,
        );
        for name in [
            "test_only",
            "test_and_feature",
            "test_or_feature",
            "mixed",
            "conditional",
            "ordinary",
            "never",
            "impossible_test",
        ] {
            f.write(&format!("{name}.rs"), "");
        }
        f.write("inner_test.rs", "#![cfg(test)]");
        f.write("unclaimed.rs", "");
        let excluded = test_only_module_sources(&f.0, &f.0.join("lib.rs"))
            .unwrap()
            .into_iter()
            .map(|p| p.file_name().unwrap().to_owned())
            .collect::<BTreeSet<_>>();
        let expected = ["test_only.rs", "test_and_feature.rs", "inner_test.rs"]
            .into_iter()
            .map(std::ffi::OsString::from)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            excluded, expected,
            "mixed, unknown, conditional, always-dead and unenrolled files must remain audited"
        );
    }
}
