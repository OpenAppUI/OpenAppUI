//! The umbrella `WidgetApp` surface an app can actually reach, read from the
//! source of `crates/openapp/src` (no build, no rustdoc).
//!
//! - No door on `WidgetApp` needs a `&mut WidgetApp` once windows are open:
//!   `run_app` takes the app by value, so `install_detached` is gone
//!   (`with_detached` is the build-time door, and `with_per_window_detached`
//!   the build-time door for windows opened later).
//! - A window's reactive title travels with its `WindowConfig`, so the
//!   `WindowId`-keyed `bind_window_title` builder is gone.
//! - `accessibility_preferences` takes any read signal, the input rule the
//!   other read-signal builders follow.
//! - `a11y_audit` says where it can be called: before `run_app` or from a test
//!   harness, never "after layout" in a running app.
//! - `single_instance` has no ordering panic, and no launch path ends the
//!   process with `std::process::exit`.
//! - A native build without the `skia` feature is refused at compile time.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use std::path::{Path, PathBuf};

fn umbrella_src(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("crates/openapp/src")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

fn widget_app_file() -> syn::File {
    syn::parse_file(&umbrella_src("widget_app.rs")).expect("widget_app.rs parses")
}

/// Every method of every inherent `impl WidgetApp` block in `file`.
fn widget_app_methods(file: &syn::File) -> Vec<syn::ImplItemFn> {
    let mut out = Vec::new();
    for item in &file.items {
        let syn::Item::Impl(block) = item else {
            continue;
        };
        if block.trait_.is_some() {
            continue;
        }
        let syn::Type::Path(path) = block.self_ty.as_ref() else {
            continue;
        };
        if path.path.segments.last().map(|s| s.ident.to_string()) != Some("WidgetApp".into()) {
            continue;
        }
        for member in &block.items {
            if let syn::ImplItem::Fn(method) = member {
                out.push(method.clone());
            }
        }
    }
    out
}

fn method(file: &syn::File, name: &str) -> Option<syn::ImplItemFn> {
    widget_app_methods(file)
        .into_iter()
        .find(|m| m.sig.ident == name)
}

fn is_pub(m: &syn::ImplItemFn) -> bool {
    matches!(m.vis, syn::Visibility::Public(_))
}

fn rustdoc(attrs: &[syn::Attribute]) -> String {
    let mut out = String::new();
    for attr in attrs {
        if !attr.path().is_ident("doc") {
            continue;
        }
        if let syn::Meta::NameValue(nv) = &attr.meta {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) = &nv.value
            {
                out.push_str(&s.value());
                out.push('\n');
            }
        }
    }
    out
}

/// The comment-free source of `pub fn NAME` in `file`, up to the next `fn`.
fn fn_source(file: &str, name: &str) -> String {
    let lexed = xtask::walk::lex(&umbrella_src(file)).expect("source lexes");
    let code = lexed.without_comments();
    let start = code
        .find(&format!("pub fn {name}"))
        .unwrap_or_else(|| panic!("`pub fn {name}` not found in {file}"));
    let rest = &code[start + 4..];
    let end = rest.find(" fn ").unwrap_or(rest.len());
    rest[..end].split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether `ty` is `impl Into<ReadSignal<AccessibilityPreferences>>` (any path prefix).
fn is_into_read_signal_of_prefs(ty: &syn::Type) -> bool {
    let syn::Type::ImplTrait(bounds) = ty else {
        return false;
    };
    bounds.bounds.iter().any(|bound| {
        let syn::TypeParamBound::Trait(t) = bound else {
            return false;
        };
        let Some(into) = t.path.segments.last() else {
            return false;
        };
        let syn::PathArguments::AngleBracketed(args) = &into.arguments else {
            return false;
        };
        into.ident == "Into"
            && args.args.iter().any(|arg| {
                let syn::GenericArgument::Type(syn::Type::Path(signal)) = arg else {
                    return false;
                };
                let Some(read) = signal.path.segments.last() else {
                    return false;
                };
                let syn::PathArguments::AngleBracketed(inner) = &read.arguments else {
                    return false;
                };
                read.ident == "ReadSignal"
                    && inner.args.iter().any(|a| {
                        matches!(a, syn::GenericArgument::Type(syn::Type::Path(p))
                            if p.path.segments.last().is_some_and(|s| s.ident == "AccessibilityPreferences"))
                    })
            })
    })
}

#[test]
fn widget_app_methods_are_read() {
    let file = widget_app_file();
    assert!(
        method(&file, "new").is_some() && method(&file, "with_detached").is_some(),
        "non-vacuity: the WidgetApp impl blocks of widget_app.rs are read"
    );
}

#[test]
fn install_detached_is_not_an_app_door() {
    let file = widget_app_file();
    let found = method(&file, "install_detached").filter(is_pub);
    assert!(
        found.is_none(),
        "openapp::WidgetApp::install_detached is public, but run_app takes the app by \
         value, so no app code holds `&mut WidgetApp` once windows open; \
         with_detached is the reachable door"
    );
}

#[test]
fn later_windows_have_a_detached_door_an_app_holds_before_run_app() {
    let file = widget_app_file();
    for name in ["with_detached", "with_per_window_detached"] {
        let door = method(&file, name)
            .filter(is_pub)
            .unwrap_or_else(|| panic!("openapp::WidgetApp::{name} is a public builder"));
        let by_value = matches!(
            door.sig.inputs.first(),
            Some(syn::FnArg::Receiver(receiver)) if receiver.reference.is_none()
        );
        assert!(
            by_value,
            "openapp::WidgetApp::{name} must take `self` by value: it is called while \
             the app is being built, before run_app takes it"
        );
    }
}

#[test]
fn bind_window_title_is_not_an_app_door() {
    let file = widget_app_file();
    let found = method(&file, "bind_window_title").filter(is_pub);
    assert!(
        found.is_none(),
        "openapp::WidgetApp::bind_window_title is public; a window's reactive title \
         travels with its WindowConfig, which reaches every window, not only MAIN"
    );
}

#[test]
fn accessibility_preferences_takes_any_read_signal() {
    let file = widget_app_file();
    let m = method(&file, "accessibility_preferences").expect("the builder exists");
    let typed: Vec<&syn::PatType> = m
        .sig
        .inputs
        .iter()
        .filter_map(|arg| match arg {
            syn::FnArg::Typed(t) => Some(t),
            syn::FnArg::Receiver(_) => None,
        })
        .collect();
    assert!(
        typed.len() == 1 && is_into_read_signal_of_prefs(&typed[0].ty),
        "WidgetApp::accessibility_preferences must take one \
         `impl Into<ReadSignal<AccessibilityPreferences>>`, like the inner builder; \
         its signature: {}",
        fn_source("widget_app.rs", "accessibility_preferences")
    );
}

#[test]
fn a11y_audit_names_the_calls_an_app_can_make() {
    let file = widget_app_file();
    let m = method(&file, "a11y_audit").expect("the audit exists");
    let doc = rustdoc(&m.attrs)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !doc.contains("after the window has laid out"),
        "a11y_audit's rustdoc asks for a call after layout, which a running app cannot make: {doc}"
    );
    assert!(
        doc.contains("before") && doc.contains("run_app") && doc.contains("test"),
        "a11y_audit's rustdoc must say it is called before `run_app` or from a test harness: {doc}"
    );
}

#[test]
fn single_instance_has_no_builder_order_panic() {
    let file = widget_app_file();
    let m = method(&file, "single_instance").expect("the door exists");
    let doc = rustdoc(&m.attrs);
    assert!(
        !doc.contains("# Panics"),
        "single_instance documents a panic; the identity is read when the launch claims"
    );
    let body = fn_source("widget_app.rs", "single_instance");
    assert!(
        !body.contains("panic!") && !body.contains("unwrap_or_else"),
        "single_instance's body still guards the builder order with a panic: {body}"
    );
}

#[test]
fn no_launch_path_exits_the_process() {
    let lexed = xtask::walk::lex(&umbrella_src("widget_app.rs")).expect("widget_app.rs lexes");
    let code = lexed.without_comments();
    assert!(
        !code.contains("process::exit"),
        "widget_app.rs ends the process with std::process::exit: no destructor of the \
         forwarded launch runs (preferences flushes, temp files, log sinks)"
    );
}

#[test]
fn a_native_build_without_skia_is_refused() {
    let lexed = xtask::walk::lex(&umbrella_src("lib.rs")).expect("lib.rs lexes");
    let code: String = lexed.without_comments().split_whitespace().collect();
    let gate = r#"#[cfg(all(not(feature="skia"),not(target_arch="wasm32")))]compile_error!("#;
    assert!(
        code.contains(gate),
        "crates/openapp/src/lib.rs has no `compile_error!` for a native build without the \
         `skia` feature (the text shaper would silently fall back to the stub)"
    );
    let manifest = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/openapp/Cargo.toml"),
    )
    .expect("read the umbrella manifest");
    assert!(
        manifest.contains("wasm32 only"),
        "the umbrella `skia` feature comment must say a build without it is wasm32 only"
    );
}
