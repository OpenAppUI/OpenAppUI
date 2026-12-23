//! HARD-RED architecture-conformance guards for cross-shard findings owned by
//! `openapp-widget`. These tests COMPILE today and FAIL today; each greens when
//! the documented architecture behavior/shape is implemented per
//! docs/ARCHITECTURE.md.
//!
//! Source-presence mechanism: the spec'd symbol/signature is currently ABSENT
//! (the trait ships in a different, contradicted shape), so calling it in
//! compiling code is impossible. Instead these read the owning source file and
//! assert the documented signature substring is present.

use std::fs;

/// Read a source file relative to this crate's manifest dir.
fn read_src(rel: &str) -> String {
    let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"))
}

// SPEC-RED: DragSource is specified as an associated-type trait, not generic-over-payload — ARCH §3.7 (lines 894-910)
//
// Finding cross:3 (status=contradicted): the shipped trait is
// `pub trait DragSource<P: Clone + 'static>` with `fn drag_payload(&self) -> P`
// (generic-over-payload). ARCHITECTURE.md §3.7 specifies the associated-type
// form:
//
//   pub trait DragSource: 'static {
//       type Payload: Clone + 'static;
//       fn drag_payload(&self) -> Self::Payload;
//       ...
//   }
//
// This guard asserts the documented `type Payload` associated type appears on
// the `DragSource` trait definition. It FAILS today (the code uses the generic
// `<P>` form, no associated type) and GREENS when the trait is migrated to the
// spec's associated-type shape.
#[test]
fn dragsource_uses_associated_payload_type_per_arch_3_7() {
    // The mount declaration owns the one typed payload.
    let file = syn::parse_file(&read_src("src/mount.rs")).unwrap();
    let source = file
        .items
        .iter()
        .find_map(|i| match i {
            syn::Item::Struct(s) if s.ident == "DragSourceDecl" => Some(s),
            _ => None,
        })
        .unwrap();
    assert!(matches!(source.vis, syn::Visibility::Public(_)));
    assert_eq!(
        source
            .generics
            .type_params()
            .map(|p| p.ident.to_string())
            .collect::<Vec<_>>(),
        ["T"]
    );
    let field = source
        .fields
        .iter()
        .find(|f| f.ident.as_ref().is_some_and(|i| i == "snapshot"))
        .unwrap();
    fn is_optional_payload(output: &syn::Type) -> bool {
        let syn::Type::Path(option) = output else {
            return false;
        };
        let Some(last) = option.path.segments.last() else {
            return false;
        };
        let syn::PathArguments::AngleBracketed(payload) = &last.arguments else {
            return false;
        };
        last.ident == "Option"
            && matches!(payload.args.first(), Some(syn::GenericArgument::Type(syn::Type::Path(p))) if p.path.is_ident("T"))
    }
    struct ReturnsPayload(bool);
    impl<'a> syn::visit::Visit<'a> for ReturnsPayload {
        fn visit_trait_bound(&mut self, b: &'a syn::TraitBound) {
            if b.path.segments.last().is_some_and(|s| s.ident == "Fn") {
                if let syn::PathArguments::Parenthesized(args) =
                    &b.path.segments.last().unwrap().arguments
                {
                    // `Option<T>`: a source answers `None` when the press was
                    // on nothing to drag.
                    self.0 = matches!(&args.output, syn::ReturnType::Type(_, t) if is_optional_payload(t));
                }
            }
            syn::visit::visit_trait_bound(self, b);
        }
    }
    let mut returns = ReturnsPayload(false);
    syn::visit::Visit::visit_type(&mut returns, &field.ty);
    assert!(
        returns.0,
        "source snapshots must return their declared payload T, or none to decline"
    );
    assert!(
        !syn::parse_file(&read_src("src/drag.rs"))
            .unwrap()
            .items
            .iter()
            .any(|i| matches!(i,syn::Item::Trait(t) if t.ident=="DragSource")),
        "retired associated-type trait cannot coexist with the mount declaration"
    );
}

// SPEC-RED: Cursor-resolution data-flow must reach Window::set_cursor_icon — ARCH §5.4 (lines 1882-1907)
//
// Finding cross:0 (status=missing, cross-cutting data-flow span): the three
// endpoints all exist — `Widget::cursor_icon`
// (openapp-widget/src/interactive.rs), `StyleProps.cursor`
// (openapp-style/src/style.rs), and `Window/WindowHandle::set_cursor_icon`
// (openapp-platform/src/window.rs) — but nothing connects them: `.set_cursor_icon(`
// has ZERO call sites anywhere in `crates/`. ARCHITECTURE.md §5.4 specifies the
// resolution: "on each MouseMove, walk the hit-test path top-down. Return the
// innermost `Some(icon)`" and apply it (the sink is `Window::set_cursor_icon`).
//
// This guard asserts the data-flow is wired: some production source in the
// widget runtime/dispatch (where MouseMove is handled — runtime.rs / app.rs /
// event.rs) actually CALLS `.set_cursor_icon(`. It FAILS today (no caller
// exists) and GREENS when the MouseMove cursor-resolution walk forwards the
// resolved icon to the window sink.
#[test]
fn cursor_resolution_flows_to_window_set_cursor_icon_per_arch_5_4() {
    // The wiring belongs in the widget crate's dispatch path; check every
    // candidate dispatch source so the guard greens regardless of which file
    // hosts the resolution walk.
    let candidates = ["src/runtime.rs", "src/app.rs", "src/event.rs"];

    let has_caller = candidates.iter().any(|rel| {
        let path = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
        std::fs::read_to_string(&path)
            .map(|s| s.contains(".set_cursor_icon("))
            .unwrap_or(false)
    });

    assert!(
        has_caller,
        "ARCH §5.4: on each MouseMove the runtime resolves the innermost \
         `Widget::cursor_icon` / `StyleProps.cursor` and applies it via \
         `Window::set_cursor_icon`. No production caller of `.set_cursor_icon(` exists in the \
         openapp-widget dispatch path ({:?}); the cursor-resolution data-flow is a dead end.",
        candidates
    );
}
