//! SPEC-RED witnesses for untestable-band ledger entry #8
//! (`docs/openapp-platform-deficiency.md` §"Untestable-band inspection
//! ledger" → "Verified production bugs" #8): **`FileDialog::title` is
//! decorative on macOS.**
//!
//! Mechanism (re-verified 2026-06-12 against the cited lines):
//!
//! * `src/macos/dialog.rs:96-103` (`configure_common`) forwards
//!   `dialog.title` to `setTitle:` ONLY. But `NSSavePanel` (and therefore
//!   `NSOpenPanel`, its subclass) has no titlebar — the macOS SDK header
//!   for `-[NSSavePanel title]` says verbatim that the title "is not
//!   displayed". The field AppKit actually renders above the file browser
//!   is `message` (`setMessage:`), which this backend never touches
//!   (`grep setMessage src/` → zero hits). Net effect: every string a
//!   caller passes through the public `FileDialog::title` builder is
//!   silently invisible in the shipped UI. Same decorative-setter class
//!   as the certification panel's IME-cap find.
//! * `src/dialog.rs:66` compounds it: the public field rustdoc promises a
//!   "window-chrome title for the panel" — chrome that does not exist.
//!
//! WITNESS SHAPE: SOURCE-STRUCTURE RED (ladder rung 2). Behavioral RED is
//! unreachable: the defect is which AppKit selector the FFI bridge invokes
//! on a live modal `NSSavePanel`; the crate's mock-backend seam
//! (`dialog.rs::with_mock_backend_captures`) intercepts BEFORE the macOS
//! backend, and no headless harness observes ObjC selector traffic. So
//! these tests `fs::read` the implicated sources and assert the structure
//! the fix must necessarily create. Comment lines are STRIPPED before
//! matching, so a comment mentioning `setMessage` cannot band-aid-green
//! the witness. Std-only (fs/path), ungated — always runs.
//!
//! These tests are RED ON PURPOSE (house truth-bomb policy, precedent
//! commit 4e72d7bb). Do not #[ignore] them; green them by fixing the
//! production mapping.

use std::fs;
use std::path::{Path, PathBuf};

/// Absolute path under this crate for a manifest-relative subpath.
fn crate_path(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)
}

/// Read a crate source file and strip comments so that matching below can
/// only be satisfied by CODE, never by a comment. Per line: drop everything
/// from the first `//` onward (covers `//`, `///`, `//!`, and trailing
/// comments). No string literal in the matched files contains `//`, so
/// this cannot eat real code in them.
fn read_comment_stripped(rel: &str) -> String {
    let path = crate_path(rel);
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));
    openapp_test_source::walk::lex(&src)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
        .collect::<Vec<_>>()
        .join("\n")
}

// SPEC-RED(ledger #8): the macOS backend must forward the dialog title to
// `setMessage:` — the field NSSavePanel actually renders. Today
// `configure_common` (src/macos/dialog.rs:96-103) calls only `setTitle:`,
// which AppKit documents as not displayed (NSSavePanel has no titlebar),
// so `FileDialog::title("...")` is invisible in the shipped UI.
//
// FIX SHAPE this witness pins: inside the title-handling path of the macOS
// backend, the title string reaches a real `panel.setMessage(...)` call
// expression (objc2-app-kit's binding of `setMessage:`). Adding a comment,
// a string literal, or an unrelated `setMessage(None)` clear does NOT fix
// the bug — the user-supplied title must be the forwarded payload.
#[test]
fn macos_dialog_forwards_title_to_set_message_per_ledger_8() {
    let code = read_comment_stripped("src/macos/dialog.rs");

    // Precondition (re-verifies the ledger's premise): the backend still
    // consumes `dialog.title`. If this fails, the title plumbing moved —
    // re-inspect the ledger entry before touching this witness.
    assert!(
        code.contains("dialog.title"),
        "premise check: src/macos/dialog.rs no longer reads `dialog.title` \
         in code — the title plumbing was restructured. Re-verify ledger #8 \
         against the new shape before editing this witness."
    );

    // The structural fact the fix must create: a real `.setMessage(` call
    // expression in non-comment code. NSSavePanel renders `message`, not
    // `title` (SDK header: the title \"is not displayed\").
    assert!(
        code.contains(".setMessage("),
        "DESIRED CONTRACT (ledger #8): `FileDialog::title` must be VISIBLE \
         on macOS. NSSavePanel has no titlebar — `setTitle:` is documented \
         by the SDK as not displayed; the rendered field is `message`. \
         src/macos/dialog.rs must forward the user's title string to the \
         panel via a real `panel.setMessage(Some(&ns_string))` call (objc2 \
         binding of `setMessage:`) in its title-configuration path \
         (today's `configure_common`, src/macos/dialog.rs:96-103). No \
         `.setMessage(` call expression exists in the file's code \
         (comments are stripped before this match, so a comment cannot \
         green it). Fix the mapping; do not weaken this assert."
    );
}

// SPEC-RED(ledger #8, companion doc pin): the public builder rustdoc at
// src/dialog.rs:66 promises the title is a "window-chrome title for the
// panel". That chrome does not exist on macOS (NSSavePanel has no
// titlebar), so the public API documentation is promising rendering that
// never happens. The fix that maps title→setMessage: must also stop the
// rustdoc from lying — describe the real rendered surface (the panel's
// message text on macOS) instead.
#[test]
fn dialog_title_rustdoc_drops_window_chrome_promise_per_ledger_8() {
    let path = crate_path("src/dialog.rs");
    let src = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{} must be readable: {e}", path.display()));

    assert!(
        !src.contains("window-chrome title for the panel"),
        "DESIRED CONTRACT (ledger #8): the public `FileDialog::title` field \
         rustdoc (src/dialog.rs:66) must not promise a \"window-chrome \
         title for the panel\" — NSSavePanel/NSOpenPanel have no titlebar \
         and the SDK documents the title as not displayed. When the \
         title→`setMessage:` mapping fix lands (see \
         macos_dialog_forwards_title_to_set_message_per_ledger_8), rewrite \
         this rustdoc to document the REAL surface: on macOS the title is \
         rendered as the panel's message text above the file browser. \
         Deleting only the phrase without fixing the macOS mapping leaves \
         the sibling witness RED — both must move together."
    );
}
