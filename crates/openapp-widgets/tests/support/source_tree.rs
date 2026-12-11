//! Source-pinned audits resolve the actual declared RichDocArea modules.
use std::{
    io,
    path::{Path, PathBuf},
};
use syn::spanned::Spanned;
/// Resolve the compiler-declared child. Source audits preserve a test-only
/// module's conditional wrapper instead of treating its body as production.
fn declared_child(path: &Path, module: &syn::ItemMod) -> io::Result<(PathBuf, bool)> {
    let mut child = path.with_extension("").join(format!("{}.rs", module.ident));
    let mut test_only = false;
    for attr in &module.attrs {
        if attr.path().is_ident("cfg") {
            let condition: syn::Path = attr.parse_args().map_err(io::Error::other)?;
            assert!(
                condition.is_ident("test"),
                "conditional RDA modules need an explicit source-audit adapter"
            );
            test_only = true;
        } else if attr.path().is_ident("path") {
            let syn::Meta::NameValue(value) = &attr.meta else {
                panic!("RDA path must be a string")
            };
            let syn::Expr::Lit(value) = &value.value else {
                panic!("RDA path must be a string")
            };
            let syn::Lit::Str(value) = &value.lit else {
                panic!("RDA path must be a string")
            };
            child = path
                .parent()
                .expect("RDA source parent")
                .join(value.value());
        } else {
            panic!("RDA module attributes need an explicit source-audit adapter");
        }
    }
    Ok((child, test_only))
}
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    let path = path.as_ref();
    let source = std::fs::read_to_string(path)?;
    if path
        .file_name()
        .is_none_or(|name| name != "rich_doc_area.rs")
    {
        return Ok(source);
    }
    let parsed = syn::parse_file(&source).map_err(io::Error::other)?;
    let starts: Vec<_> = std::iter::once(0)
        .chain(source.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let mut replacements = Vec::new();
    for item in parsed.items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        if module.content.is_some() {
            continue;
        }
        let (child, test_only) = declared_child(path, &module)?;
        let child = std::fs::read_to_string(child)?;
        // Inlined, the child's inner docs would not parse: the one lexer (`xtask::walk`) demotes them.
        let text = xtask::walk::lex(&child)
            .map_err(io::Error::other)?
            .inner_docs_as_plain();
        let text = if test_only {
            format!("#[cfg(test)]\nmod {} {{\n{text}\n}}", module.ident)
        } else {
            text
        };
        let span = module.span();
        let first = span.start();
        let last = span.end();
        replacements.push((
            starts[first.line - 1] + first.column,
            starts[last.line - 1] + last.column,
            text,
        ));
    }
    let mut combined = source;
    for (first, last, child) in replacements.into_iter().rev() {
        combined.replace_range(first..last, &child);
    }
    Ok(combined)
}
/// Whether `path` is a module file [`read_to_string`] already inlines into its
/// parent as a declared private module (`rich_doc_area/<module>.rs`): a census that walks every source file
/// counts it through the parent, never twice.
#[allow(dead_code)]
pub fn is_inlined_module(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    let Some(dir) = path
        .parent()
        .filter(|dir| dir.file_name().is_some_and(|name| name == "rich_doc_area"))
    else {
        return false;
    };
    let root = dir.with_extension("rs");
    if !root.is_file() {
        return false;
    }
    let source = std::fs::read_to_string(&root).expect("RDA module owner source");
    let parsed = syn::parse_file(&source).expect("RDA module owner syntax");
    parsed.items.into_iter().any(|item| {
        let syn::Item::Mod(module) = item else {
            return false;
        };
        if module.content.is_some() {
            return false;
        }
        declared_child(&root, &module)
            .expect("declared RDA source module")
            .0
            == path
    })
}

/// Whether every compiler-declared path to this file requires the test flag.
/// This delegates to the shared Cargo/module inventory. The disk census still
/// includes orphan files, unknown cfgs and files with any production path.
/// Resolve both libraries once per test process; inline scopes remain the
/// individual audit's responsibility.
#[allow(dead_code)]
pub fn is_test_only_module(path: impl AsRef<Path>) -> bool {
    use std::{collections::BTreeSet, sync::OnceLock};
    static TEST_ONLY: OnceLock<BTreeSet<PathBuf>> = OnceLock::new();
    let excluded = TEST_ONLY.get_or_init(|| {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = xtask::walk::workspace_root(manifest).expect("source audit workspace");
        let workspace = xtask::roster::load(&root).expect("source audit Cargo targets");
        xtask::feature_test_inventory::test_only_workspace_sources(&workspace)
            .expect("compiler-declared source audit scope")
            .into_iter()
            .collect()
    });
    excluded.contains(&path.as_ref().canonicalize().expect("source audit file"))
}
