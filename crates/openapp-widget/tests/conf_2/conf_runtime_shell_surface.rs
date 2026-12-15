//! Source-presence witnesses for the reactive / app-shell surface:
//!
//! - `ReplaceAllTransaction` carries no public state: the hidden `state` field
//!   and the `ReplaceAllTransactionState` type leave the public surface; a
//!   custom `Findable` reads its token back through
//!   `ReplaceAllTransaction::edit_history_token(&self)`.
//! - The accessibility audit names no internal document or gap id.
//! - `WidgetApp`'s rustdoc and comments carry no internal tag, and
//!   `with_app_id` states the Linux `.desktop` basename rule.
//! - A refused menu policy is documented as loud (stderr in debug builds).
//! - `auto_refresh` documents that it keeps the prior value.

#![forbid(unsafe_code)]

use std::path::PathBuf;

fn read(rel: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// The rustdoc block of the first item containing `item`, read through the
/// one lexer (`item` is found in the code view, so a mention in a comment or
/// a literal is passed over; attributes between doc and item are skipped).
fn rustdoc_above(src: &str, item: &str) -> String {
    let lexed = xtask::walk::lex(src).expect("source-presence input must lex");
    let found = lexed
        .code()
        .find(item)
        .unwrap_or_else(|| panic!("{item} not found"));
    let line_start = lexed.code()[..found].rfind('\n').map_or(0, |n| n + 1);
    lexed
        .doc_before(line_start)
        .iter()
        .map(|comment| comment.text.trim())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn replace_all_transaction_has_no_public_state() {
    let findable = read("src/findable.rs");
    assert!(
        !findable.contains("pub state:"),
        "ReplaceAllTransaction must not carry a public (hidden) state field"
    );
    assert!(
        !findable.contains("pub enum ReplaceAllTransactionState"),
        "the transaction state type must not be public"
    );
    assert!(
        findable.contains("pub fn edit_history_token(&self) -> Option<u64>"),
        "a custom Findable reads its token back through edit_history_token(&self)"
    );
    assert!(
        findable.contains("pub fn with_edit_history_token(token: u64) -> Self"),
        "the token constructor is with_edit_history_token"
    );
    for rel in ["src/lib.rs", "../openapp/src/lib.rs"] {
        assert!(
            !read(rel).contains("ReplaceAllTransactionState"),
            "{rel} must not re-export ReplaceAllTransactionState"
        );
    }
}

#[test]
fn the_accessibility_audit_names_no_internal_document() {
    let src = read("src/a11y_audit.rs");
    for token in ["GAPS", "G14"] {
        assert!(
            !src.contains(token),
            "a11y_audit.rs (rustdoc and the strict panic text) names `{token}`"
        );
    }
}

#[test]
fn widget_app_rustdoc_carries_no_internal_tag() {
    let src = read("src/app.rs");
    assert!(
        !src.contains("api-deref-removal"),
        "app.rs carries the internal tag `api-deref-removal`"
    );
    let doc = rustdoc_above(&src, "pub fn with_app_id(");
    assert!(
        doc.contains(".desktop"),
        "with_app_id states that the Linux `.desktop` file's basename must equal the app id:\n{doc}"
    );
}

#[test]
fn a_refused_menu_policy_is_documented_as_loud() {
    let src = read("src/app.rs");
    let doc = rustdoc_above(&src, "pub fn menu_bar_presentation(");
    let conflicts = doc
        .split("# Policy conflicts")
        .nth(1)
        .expect("a `# Policy conflicts` section");
    assert!(
        conflicts.contains("stderr"),
        "the policy-conflict section says a debug build writes a stderr line:\n{conflicts}"
    );
}

#[test]
fn auto_refresh_documents_the_kept_prior_value() {
    let src = read("src/scoped_resource.rs");
    let doc = rustdoc_above(&src, "pub fn auto_refresh(");
    assert!(
        doc.contains("Reloading"),
        "auto_refresh's rustdoc states that a tick keeps the prior value (Reloading):\n{doc}"
    );
}
