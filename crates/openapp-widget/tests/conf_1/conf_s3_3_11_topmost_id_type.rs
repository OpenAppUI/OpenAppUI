//! HARD-RED architecture-conformance guard — ARCHITECTURE.md §3.11:
//! `Runtime::popup_stack_topmost_id` must return `Option<PopupId>` — the
//! topmost popup's stable opaque stack-handle type (the type the whole
//! §3.11 stack API speaks: push_popup → PopupId, pop_popup(PopupId),
//! set_popup_bounds(PopupId, …)). Returning a raw arena `WidgetId` leaks
//! the arena-slot identity into a stack-API getter.
//!
//! Doc signature (ARCHITECTURE.md §3.11, L1714):
//!   `pub fn popup_stack_topmost_id(&self) -> Option<PopupId>;`
//!
//! Code gap (crates/openapp-widget/src/runtime.rs:3098): the shipped
//! method is
//!   `pub fn popup_stack_topmost_id(&self) -> Option<WidgetId>`
//! (it maps the entry through `e.id.widget_id()`), NOT the documented
//! `Option<PopupId>`.
//!
//! This is a SOURCE-PRESENCE conformance test (AP#15): it references NO
//! crate symbols (so it always COMPILES), reads the owning crate source
//! and asserts the exact spec'd normalized return type is present. It
//! FAILS today (the return type is `Option<WidgetId>`) and GREENS once
//! the method's return type is the documented `Option<PopupId>`.
//!
//! DO NOT `#[ignore]` or delete this test — it is a TRACKED intentional RED.

#![forbid(unsafe_code)]

/// Reads a file relative to this crate's manifest dir (crates/openapp-widget).
fn read_crate_source(relative_path: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative_path);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|e| panic!("failed to read crate source {abs}: {e}"))
}

/// Collapse all ASCII whitespace runs to a single space so signature matching
/// is robust to formatting/line-wrapping in the source. Strips line-comments
/// first (drops lines whose trimmed start is `//`) so a doc-comment containing
/// the literal signature cannot false-green the assertion.
fn normalize_ws(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// **§3.11 L1714 — `popup_stack_topmost_id() -> Option<PopupId>`.**
///
/// RED today: src/runtime.rs declares `popup_stack_topmost_id(&self) ->
/// Option<WidgetId>` (runtime.rs:3098), leaking the arena `WidgetId`; the
/// spec'd `Option<PopupId>` return is absent. GREEN once the return type
/// is the documented `Option<PopupId>`.
#[test]
fn popup_stack_topmost_id_returns_popup_id_red() {
    let src = read_crate_source("src/runtime.rs");
    assert!(
        src.contains("fn popup_stack_topmost_id"),
        "precondition: Runtime should already expose a `popup_stack_topmost_id` fn in \
         src/runtime.rs (ARCH §3.11 L1487)"
    );
    let norm = normalize_ws(&src);
    // Accept either the bare `PopupId` (doc-literal form) or the file's
    // `crate::popup::PopupId` qualification convention, so the GREEN target
    // does not hinge on the fixer adding a `use` import. The discriminating
    // gap is the element type: `PopupId` (stack-handle) vs. the shipped
    // `WidgetId` (arena slot).
    let returns_popup_id = norm.contains("fn popup_stack_topmost_id(&self) -> Option<PopupId>")
        || norm.contains("fn popup_stack_topmost_id(&self) -> Option<crate::popup::PopupId>");
    assert!(
        returns_popup_id,
        "ARCH §3.11 L1487: Runtime::popup_stack_topmost_id must return the stable stack-handle \
         type, i.e. signature `pub fn popup_stack_topmost_id(&self) -> Option<PopupId>`, but \
         current code returns `Option<WidgetId>` (runtime.rs:1921), leaking the arena-slot \
         identity into a stack-API getter"
    );
}
