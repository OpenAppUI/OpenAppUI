//! **One identity door, one clock owner** (card `w6-06a`).
//!
//! Identity: an app declares the window it stands for (`App::primary_window`,
//! set by `WidgetApp::new_as`), and everything else READS it — the headless
//! harness, the widget app's menu bar / overlay / geometry key / menu-focus
//! fallback, the testkit. `WindowId::MAIN` is written only in the default
//! constructors; a second door (`HeadlessHarness::with_window_id`) that could
//! disagree with the app is gone. A wrapper app (the umbrella `WidgetApp` around
//! the widget crate's) that forwards the `App` methods must forward
//! `primary_window` too — a default-returning trait method is otherwise
//! silently `MAIN` for it.
//!
//! Clock: ONE owner writes the thread's clock override and wall anchor
//! (`openapp_platform::clock_scope`); the harness, the session harness and the
//! input-trace tests go through it, and every harness door enters it first.
//!
//! Source arms (no build). The failure text lists every site.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use syn::visit::Visit;

use crate::conf_w568_harness_primary_window::main_uses;

fn crates_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(crates_dir().join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("target" | ".git")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

// ── Identity ─────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=source-arm; mechanism=WindowId::MAIN is written only in the default constructors
#[test]
fn window_main_is_written_only_in_the_default_constructors() {
    let mut findings = Vec::new();
    // (file, the enclosing fns allowed to name MAIN)
    for (rel, allowed) in [
        // `build` and the test-only `new_once` are default-window constructors
        // like `new` (hot reload tier 2: `new` no longer backs them, as they
        // take a state builder / a one-shot body).
        (
            "openapp-widget/src/app.rs",
            &["new", "new_once", "build"][..],
        ),
        ("openapp-widgets-testkit/src/lib.rs", &[][..]),
        ("openapp-widgets-testkit/src/runtime_probe.rs", &[][..]),
    ] {
        for f in main_uses(&read(rel)) {
            if !allowed.contains(&f.as_str()) {
                findings.push(format!(
                    "{rel}: `WindowId::MAIN` in `{f}` — read the app's window (`primary_window()` / \
                     the harness's `window_id()`)"
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w6-06a identity]\n{}",
        findings.join("\n")
    );
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=source-arm; mechanism=one identity door — the harness has no second door that could disagree with the app
#[test]
fn the_harness_has_one_identity_door() {
    let src = read("openapp-platform/src/headless.rs");
    assert!(
        !src.contains("pub fn with_window_id("),
        "[w6-06a identity] `HeadlessHarness::with_window_id` is a second identity door that can \
         disagree with the app; the harness reads `App::primary_window` (tombstoned)"
    );
}

/// The method names of `pub trait App`.
fn app_trait_methods() -> BTreeSet<String> {
    let file = syn::parse_file(&read("openapp-platform/src/app.rs")).expect("app.rs parses");
    for item in &file.items {
        if let syn::Item::Trait(t) = item {
            if t.ident == "App" {
                return t
                    .items
                    .iter()
                    .filter_map(|i| match i {
                        syn::TraitItem::Fn(f) => Some(f.sig.ident.to_string()),
                        _ => None,
                    })
                    .collect();
            }
        }
    }
    panic!("`pub trait App` not found in openapp-platform/src/app.rs");
}

/// Every `impl App for X` in a source: `(X, forwards an App method to a field,
/// defines primary_window)`.
struct AppImpls<'m> {
    methods: &'m BTreeSet<String>,
    found: Vec<(String, bool, bool)>,
}

struct ForwardsToField<'m> {
    methods: &'m BTreeSet<String>,
    forwards: bool,
}

impl<'a> Visit<'a> for ForwardsToField<'_> {
    fn visit_expr_method_call(&mut self, call: &'a syn::ExprMethodCall) {
        // `self.<field>.<app method>(…)` (possibly through `.borrow_mut()` etc.).
        let mut receiver = &*call.receiver;
        while let syn::Expr::MethodCall(inner) = receiver {
            receiver = &*inner.receiver;
        }
        if let syn::Expr::Field(field) = receiver {
            let on_self = matches!(&*field.base, syn::Expr::Path(p) if p.path.is_ident("self"));
            if on_self && self.methods.contains(&call.method.to_string()) {
                self.forwards = true;
            }
        }
        syn::visit::visit_expr_method_call(self, call);
    }
}

impl<'a> Visit<'a> for AppImpls<'_> {
    fn visit_item_impl(&mut self, imp: &'a syn::ItemImpl) {
        let is_app = imp
            .trait_
            .as_ref()
            .is_some_and(|(_, path, _)| path.segments.last().is_some_and(|s| s.ident == "App"));
        if is_app {
            let name = match &*imp.self_ty {
                syn::Type::Path(p) => p
                    .path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default(),
                _ => "?".into(),
            };
            let mut fwd = ForwardsToField {
                methods: self.methods,
                forwards: false,
            };
            fwd.visit_item_impl(imp);
            let defines = imp
                .items
                .iter()
                .any(|i| matches!(i, syn::ImplItem::Fn(f) if f.sig.ident == "primary_window"));
            self.found.push((name, fwd.forwards, defines));
        }
        syn::visit::visit_item_impl(self, imp);
    }
}

/// Parses the `impl … App for …` blocks of `source` and nothing around them:
/// the files that have one add up to 2 MB.
fn app_impls(source: &str, methods: &BTreeSet<String>) -> Vec<(String, bool, bool)> {
    let lexed = openapp_test_source::walk::lex(source).expect("a source of this workspace lexes");
    // As long as `source`, with comments and literals blanked.
    let code = lexed.code();
    let mut v = AppImpls {
        methods,
        found: Vec::new(),
    };
    for (at, _) in code.match_indices("App for ") {
        let head = code[..at].rfind([';', '{', '}']).map_or(0, |i| i + 1);
        let Some(start) = code[head..at].find("impl").map(|i| head + i) else {
            continue;
        };
        let mut depth = 0;
        let end = code[at..].find(|c| {
            depth += i32::from(c == '{') - i32::from(c == '}');
            c == '}' && depth == 0
        });
        let end = at + end.expect("the impl block closes") + 1;
        let block = syn::parse_str(&source[start..end]).expect("an impl block parses");
        v.visit_item_impl(&block);
    }
    v.found
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=source-arm; mechanism=a wrapper App forwards primary_window, so the trait default is never silently MAIN for it
#[test]
fn every_wrapper_app_forwards_its_window() {
    let methods = app_trait_methods();
    assert!(
        methods.contains("draw") && methods.contains("on_event"),
        "the App trait was read: {methods:?}"
    );
    let root = crates_dir().join("..");
    let mut files = Vec::new();
    for dir in ["crates", "examples", "tests", "xtask"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut impls = 0;
    let mut findings = Vec::new();
    for path in &files {
        let source = std::fs::read_to_string(path).unwrap_or_default();
        if !source.contains("App for") {
            continue;
        }
        for (name, forwards, defines) in app_impls(&source, &methods) {
            impls += 1;
            if forwards && !defines {
                findings.push(format!(
                    "{}: `impl App for {name}` forwards App methods to an inner app but not \
                     `primary_window` — it would report MAIN whatever window it wraps",
                    path.strip_prefix(&root).unwrap_or(path).display()
                ));
            }
        }
    }
    assert!(
        impls > 20,
        "the scan found the workspace's App impls ({impls})"
    );
    assert!(
        findings.is_empty(),
        "[w6-06a forwarding]\n{}",
        findings.join("\n")
    );
}

/// Non-vacuity of the forwarding detector.
#[test]
fn the_forwarding_arm_sees_a_wrapper() {
    let methods: BTreeSet<String> = ["draw", "on_event", "primary_window"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let found = app_impls(
        r#"
        impl App for Leaf { fn draw(&mut self) { paint() } }
        impl App for Wrapper { fn draw(&mut self) { self.inner.draw() } }
        impl App for Good { fn draw(&mut self) { self.inner.draw() } fn primary_window(&self) -> W { self.inner.primary_window() } }
        impl App for Cell { fn draw(&mut self) { self.inner.borrow_mut().draw() } }
        "#,
        &methods,
    );
    assert_eq!(
        found,
        vec![
            ("Leaf".into(), false, false),
            ("Wrapper".into(), true, false),
            ("Good".into(), true, true),
            ("Cell".into(), true, false),
        ]
    );
}

// ── Clock ────────────────────────────────────────────────────────────────

/// The non-comment lines of `source` (before any `#[cfg(test)] mod tests`
/// when `prod_only`) that call `name(`.
fn calls(source: &str, name: &str, prod_only: bool) -> Vec<usize> {
    let body = if prod_only {
        source
            .split("#[cfg(test)]\nmod tests")
            .next()
            .unwrap_or(source)
    } else {
        source
    };
    openapp_test_source::walk::lex(body)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .enumerate()
        .filter(|(_, l)| {
            let t = l.trim_start();
            (t.contains(&format!("::{name}(")) || t.contains(&format!(" {name}(")))
                && !t.contains(&format!("fn {name}("))
        })
        .map(|(i, _)| i + 1)
        .collect()
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=source-arm; mechanism=one clock owner writes the thread's override and wall anchor
#[test]
fn only_the_clock_owner_writes_the_clock() {
    let mut findings = Vec::new();
    for rel in [
        "openapp-platform/src/headless.rs",
        "openapp-platform/src/headless_session.rs",
        "openapp-platform/src/input_trace.rs",
    ] {
        let src = read(rel);
        for name in ["set_override", "set_wall_anchor"] {
            for line in calls(&src, name, false) {
                findings.push(format!(
                    "{rel}:{line}: `{name}(` — go through the clock owner (clock_scope)"
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "[w6-06a clock owner]\n{}",
        findings.join("\n")
    );
}

/// The `pub fn`s (with a `self` receiver) of `impl … <Type>` blocks whose
/// first statement is not `<receiver>.enter_clock()`.
fn doors_not_entering(source: &str, ty: &str) -> Vec<String> {
    let file = syn::parse_file(source).expect("parses");
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(imp) = item else { continue };
        if imp.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(p) = &*imp.self_ty else {
            continue;
        };
        if p.path.segments.last().is_none_or(|s| s.ident != ty) {
            continue;
        }
        for i in &imp.items {
            let syn::ImplItem::Fn(f) = i else { continue };
            if !matches!(f.vis, syn::Visibility::Public(_)) || f.sig.receiver().is_none() {
                continue;
            }
            let first = f.block.stmts.first().map(|s| {
                let mut text = String::new();
                if let syn::Stmt::Expr(syn::Expr::MethodCall(c), _) = s {
                    text = c.method.to_string();
                }
                text
            });
            if first.as_deref() != Some("enter_clock") {
                out.push(f.sig.ident.to_string());
            }
        }
    }
    out
}

// SEAM-TEST-TAXONOMY: cell=D10 × L6; kind=source-arm; mechanism=every harness door enters its clock first (sticky: the acting harness's clock is the thread's)
#[test]
fn every_harness_door_enters_its_clock() {
    let mut findings = Vec::new();
    for (rel, ty) in [
        ("openapp-platform/src/headless.rs", "HeadlessHarness"),
        ("openapp-platform/src/headless.rs", "HeadlessEnv"),
        ("openapp-platform/src/headless_session.rs", "SessionHarness"),
    ] {
        let doors = doors_not_entering(&read(rel), ty);
        if !doors.is_empty() {
            findings.push(format!(
                "{rel} `{ty}`: {} door(s) do not enter the clock first: {doors:?}",
                doors.len()
            ));
        }
    }
    assert!(
        findings.is_empty(),
        "[w6-06a doors]\n{}",
        findings.join("\n")
    );
}
