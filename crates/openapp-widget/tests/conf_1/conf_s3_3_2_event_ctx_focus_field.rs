//! §3.2 CONFORMANCE — `EventCtx` has NO public focus field; deferred
//! `request_focus` + runtime auto-focus fallback (P1.9.1 / SA28).
//!
//! AP#15 HARD-RED source-presence guard (NOT trybuild — the prior `ui/`
//! compile-PASS driver was deleted; re-authored to the canonical
//! source-presence form per the `spec_red_arch-s3-interaction-primitives.rs`
//! precedent).
//!
//! **Code-right ruling (3-0):** `docs/build/arch-s3/ARCH_CALLS_BRIEF.md` §3.2.
//! The stale doc declared a directly-mutable `pub focus: &'a mut FocusManager`
//! field. The shipped design deliberately does NOT expose one: focus is not
//! mutated mid-dispatch. A handler defers a request via
//! `EventCtx::request_focus(WidgetHandle)`, applied at end-of-dispatch
//! (idempotent last-write-wins), with a runtime auto-focus fallback. This is
//! the considered design (defense-in-depth + routing predictability + the
//! no-mutable-internals convention); the doc was reconciled to match
//! (the `pub focus` field declaration was removed from ARCHITECTURE.md §3.2).
//!
//! EventCtx borrows a crate-private DispatchEffects accumulator. Handlers write
//! deferred focus requests through request_focus; runtime completion applies
//! them after the walk. This guard protects that deferred boundary and rejects
//! exposing a directly mutable FocusManager to handlers.

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Drop whole-line comments (lines whose trimmed start is `//`, which covers
/// `//`, `///`, and `//!`) so a doc-comment containing the literal cannot
/// false-green the scan.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

#[test]
fn event_ctx_uses_deferred_focus_not_public_focus_field() {
    let src = read_crate_source("src/event.rs");
    let code = strip_line_comments(&src);
    assert!(
        code.contains("struct EventCtx"),
        "precondition: EventCtx struct should exist in src/event.rs"
    );
    let norm = normalize_ws(&code);
    assert!(
        norm.contains("pub(crate) effects: &'a mut DispatchEffects"),
        "EventCtx must borrow the complete deferred output accumulator"
    );
    assert!(norm.contains("pub focus_request: Option<WidgetId>"));
    assert!(norm.contains("self.effects.focus_request = Some(widget.id());"));
    // Code-right contract (1): there must be NO public, directly-mutable
    // focus-manager field. That was the stale doc spec; the shipped design
    // forbids mid-dispatch focus mutation.
    assert!(
        !norm.contains("pub focus: &'a mut FocusManager"),
        "ARCH §3.2 (code-right, ARCH_CALLS_BRIEF.md §3.2): EventCtx must NOT \
         expose a public, directly-mutable focus manager \
         `pub focus: &'a mut FocusManager` (that's the stale doc spec). The \
         shipped design defers focus via `request_focus` + a runtime \
         auto-focus fallback (P1.9.1 / SA28) — re-adding the public field is a \
         regression to the rejected mid-dispatch-mutation model."
    );
    // Code-right contract (2): the deferred-focus method MUST exist so a
    // handler can request focus, applied at end-of-dispatch.
    assert!(
        norm.contains("pub fn request_focus<W: ?Sized>(&mut self, widget: WidgetHandle<W>)"),
        "ARCH §3.2 (P1.9.1): EventCtx must provide deferred focus via the \
         `pub fn request_focus<W: ?Sized>(&mut self, widget: WidgetHandle<W>)` \
         method (event.rs:430) — the end-of-dispatch focus mechanism that \
         replaces the stale public `focus` field."
    );
}
