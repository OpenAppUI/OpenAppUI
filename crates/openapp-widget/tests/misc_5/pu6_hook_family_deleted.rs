//! # INTENTIONAL RED — PU-6 hook-family-deleted source-presence certificate.
//!
//! EXPECTED TO FAIL until **popup-unification PU-6** (delete the `__p4_3_*`
//! __test-support hook family from the `Popup<W>` widget once PU-1's
//! `Runtime::push_popup<W>(Popup<W>) -> PopupId` mount wrapper + PU-2's
//! `Runtime::dismiss_popup(id, reason)` teardown subsume its whole body).
//!
//! ## The gap this certificate pins (RED at HEAD)
//!
//! `crates/openapp-widget/src/popup.rs` still declares the four
//! `#[doc(hidden)] pub fn __p4_3_*` __test-support hooks on `impl<W: Widget>
//! Popup<W>`:
//!
//! - `pub fn __p4_3_mount(...)`             — popup.rs:536
//! - `pub fn __p4_3_unmount(...)`           — popup.rs:580
//! - `pub fn __p4_3_set_content_bounds(...)`— popup.rs:594
//! - `pub fn __p4_3_is_mounted(...)`        — popup.rs:614
//!
//! These are the spec-faithful mount/teardown mirror the whole §3.11 test
//! corpus drives INSTEAD of the production `EventCtx::mount_popup` route (the
//! drift source ARCHITECTURE.md §3.11 documents away). PU-6 DELETES all four
//! (plus the `PopupMount` bookkeeping struct + the `self.mount` RefCell they
//! drive) and migrates the 62 genuine call sites onto the first-class
//! `push_popup<W>` / `dismiss_popup` / `set_popup_bounds` API.
//!
//! ## Why this is band-aid-immune (AP#15)
//!
//! The certificate reads the REAL crate source of `src/popup.rs`, **strips
//! `//` line comments and `/* */` block comments** so a rustdoc mention
//! (there are five: popup.rs:347/410/529/567/744, all `///`/`//` prose that
//! reference `[`Popup::__p4_3_mount`]` etc.) can NEVER false-green it, then
//! **ws-normalizes** and asserts the ABSENCE of the exact declaration tokens
//! `fn __p4_3_mount` / `fn __p4_3_unmount` / `fn __p4_3_set_content_bounds` /
//! `fn __p4_3_is_mounted`. The declaration token `fn __p4_3_mount` survives
//! comment-stripping ONLY when the literal `pub fn __p4_3_mount(` declaration
//! remains — a `///` mention like `[`Self::__p4_3_mount`]` contains
//! `Self::__p4_3_mount`, NOT `fn __p4_3_mount`, and is stripped regardless.
//! Nothing but the actual DELETION of the four `fn` bodies can satisfy it:
//! no doc rewrite, no `#[cfg(test)]` gate, no rename-to-private (a private
//! `fn __p4_3_mount` still carries the `fn __p4_3_mount` token) greens it.
//! This is the card's OWN gate — RED stays RED until the deletion lands.
//!
//! ## Production mechanism that greens it
//!
//! PU-6 deletes the four `#[doc(hidden)] pub fn __p4_3_{mount,unmount,
//! set_content_bounds,is_mounted}` declarations from `popup.rs` (mount:536,
//! unmount:580, set_content_bounds:594, is_mounted:614) and the `PopupMount`
//! /`self.mount` bookkeeping — the PU-1 wrapper subsumes their bodies. Once
//! those four `fn` declarations are gone, the comment-stripped, ws-normalized
//! source no longer contains any of the four tokens, and every arm greens.
//!
//! ## AP#18 revert-replay
//!
//! Re-adding ANY of the four `pub fn __p4_3_*` declarations to `popup.rs`
//! re-introduces its `fn __p4_3_*` declaration token into the comment-stripped
//! source → the corresponding arm re-REDs. The certificate is exactly as
//! strong as "the four hooks are gone from real code."
//!
//! ## DO NOT
//!
//! Do NOT delete this file. Do NOT add `#[ignore]`. Do NOT weaken, invert, or
//! comment out any assertion. It is an intentional RED acceptance gate on
//! `main` and flips GREEN only when the PU-6 deletion lands (never by editing
//! the test).
//!
//! Registry: docs/build/popup-unification/INDEX.md (RED-test registry, PU-6).

#![forbid(unsafe_code)]

// ── Source-reading helpers (the established source-presence idiom —
//    `seam_hookrm_register_children_first_class_certificate.rs:110-153`). ───────
fn read_widget_crate_src(rel: &str) -> String {
    let abs = format!("{}/{}", env!("CARGO_MANIFEST_DIR"), rel);
    std::fs::read_to_string(&abs)
        .unwrap_or_else(|_| panic!("RED (setup): {abs} must exist — re-anchor this certificate."))
}

/// Strip `/* … */` block comments and `// …` line comments so the certificate
/// asserts on REAL CODE, never on prose that mentions the old tokens.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The comment-stripped, ws-normalized real code of `src/popup.rs`.
fn popup_code() -> String {
    normalize_ws(&strip_comments(&read_widget_crate_src("src/popup.rs")))
}

// ───────────────────────────────────────────────────────────────────────────
// CERT — none of the four `__p4_3_*` `fn` declarations remain in popup.rs CODE.
//
// Each arm asserts the ABSENCE of one declaration token. The tokens are the
// declaration form `fn __p4_3_NAME` (not the call form `.__p4_3_NAME(` or the
// doc form `Self::__p4_3_NAME`), so ONLY the literal `pub fn __p4_3_NAME(`
// declaration surviving comment-stripping can RED an arm.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn cert_p4_3_mount_declaration_deleted() {
    let code = popup_code();
    assert!(
        !code.contains("fn __p4_3_mount"),
        "PU-6: `Popup::__p4_3_mount` declaration (popup.rs:536) must be DELETED — \
         the PU-1 `Runtime::push_popup<W>(Popup<W>) -> PopupId` wrapper subsumes it. \
         A residual `fn __p4_3_mount` declaration token was found in popup.rs CODE."
    );
}

#[test]
fn cert_p4_3_unmount_declaration_deleted() {
    let code = popup_code();
    assert!(
        !code.contains("fn __p4_3_unmount"),
        "PU-6: `Popup::__p4_3_unmount` declaration (popup.rs:580) must be DELETED — \
         the PU-2 `Runtime::dismiss_popup(id, reason)` teardown subsumes it. \
         A residual `fn __p4_3_unmount` declaration token was found in popup.rs CODE."
    );
}

#[test]
fn cert_p4_3_set_content_bounds_declaration_deleted() {
    let code = popup_code();
    assert!(
        !code.contains("fn __p4_3_set_content_bounds"),
        "PU-6: `Popup::__p4_3_set_content_bounds` declaration (popup.rs:594) must be \
         DELETED — callers migrate to the already-public \
         `Runtime::set_popup_bounds(id, rect)`. A residual \
         `fn __p4_3_set_content_bounds` declaration token was found in popup.rs CODE."
    );
}

#[test]
fn cert_p4_3_is_mounted_declaration_deleted() {
    let code = popup_code();
    assert!(
        !code.contains("fn __p4_3_is_mounted"),
        "PU-6: `Popup::__p4_3_is_mounted` declaration (popup.rs:614) must be DELETED — \
         callers migrate to `Runtime::popup_stack_depth()` / \
         `Runtime::popup_stack_topmost_id()`. A residual `fn __p4_3_is_mounted` \
         declaration token was found in popup.rs CODE."
    );
}

// ───────────────────────────────────────────────────────────────────────────
// CERT (aggregate) — belt-and-suspenders single-assertion form: the four
// declaration tokens are collectively absent. A regression that re-adds ANY
// one re-REDs this arm too (redundant with the per-fn arms above, kept so a
// single failing test name names the whole family).
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn cert_hook_family_fully_deleted() {
    let code = popup_code();
    let residuals: Vec<&str> = [
        "fn __p4_3_mount",
        "fn __p4_3_unmount",
        "fn __p4_3_set_content_bounds",
        "fn __p4_3_is_mounted",
    ]
    .into_iter()
    .filter(|tok| code.contains(tok))
    .collect();

    assert!(
        residuals.is_empty(),
        "PU-6: the whole `__p4_3_*` hook family must be DELETED from popup.rs CODE \
         (comment-stripped, ws-normalized). Residual declaration token(s): {residuals:?}. \
         The PU-1 `push_popup<W>` wrapper + PU-2 `dismiss_popup` teardown + public \
         `set_popup_bounds` / `popup_stack_depth` / `popup_stack_topmost_id` readers \
         subsume every one of these __test-support hooks."
    );
}
