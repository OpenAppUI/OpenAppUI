//! A5-22 source-presence GUARD — `menu_action_helper.rs` documents
//! `NSMenuItem::setTarget:` HONESTLY (weak / non-retaining) and the actual
//! keep-alive (`TARGET_REGISTRY`'s strong `Retained`) is the one the code
//! relies on.
//!
//! ## The inversion this pins
//!
//! `NSMenuItem`'s `target` property is a WEAK (non-retaining) reference —
//! `setTarget:` does NOT retain the object. The module doc claimed the
//! opposite ("`setTarget:` retains the target object … the NSMenuItem's strong
//! retain keeps it alive"), framing the process-scoped `TARGET_REGISTRY` as a
//! "belt-and-braces" paranoid extra. That inverts the real lifecycle: because
//! the property is weak, the registry's strong `Retained` clone is the SOLE
//! owner keeping each `OpenAppMenuActionTarget` alive after the helper's local
//! handle drops. Remove the registry push and every menu click would message a
//! deallocated (weak-zeroed) target.
//!
//! ## Why source-presence (AP#15), not a live behavioral pop
//!
//! Exercising the keep-alive end-to-end needs the AppKit main thread + a live
//! NSMenu tracking loop — `MainThreadMarker::new()` returns `None` on libtest
//! worker threads, so `attach_target_action_to_nsmenuitem` no-ops off-main (the
//! main-thread `tests/native_menu_macos_smoke.rs` probe
//! `p4_8_fix2_nsmenu_action_click_fires_on_select_closure` is the live test).
//! The load-bearing invariants that CAN be pinned automatically, on every OS,
//! are: (1) the attach fn stores a strong `Retained` in `TARGET_REGISTRY` (the
//! real keep-alive), and (2) the doc names the property WEAK and the registry
//! as the keep-alive — not AppKit's non-existent retain. Both are read from the
//! production source at runtime (`std::fs`, so a moved file fails loudly).
//!
//! ## AP#18 (revert-replay)
//!
//! Reverting the doc back to "`setTarget:` retains the target" re-adds the
//! forbidden token → `doc_does_not_claim_settarget_retains` RED. Removing the
//! `TARGET_REGISTRY.with(|r| r.borrow_mut().push(target))` keep-alive line →
//! `attach_stores_strong_retain_in_registry` RED.
//!
//! ## DO NOT delete / DO NOT `#[ignore]`
//!
//! Dependency-free (std-only), ungated — it reads the source file on every OS.

use std::fs;
use std::path::{Path, PathBuf};

/// The A5-22 module under this crate's `src/`.
const HELPER_RS: &str = "macos/menu_action_helper.rs";

fn src_file(rel: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(rel);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("src/{rel} must be readable at {}: {e}", path.display()))
}

/// Drop every line whose first non-whitespace token starts a line comment, so a
/// COMMENT cannot green a code-structure assertion.
fn strip_comment_lines(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// The keep-alive: the attach fn must store a STRONG `Retained` in the
/// process-scoped registry. Because `setTarget:` is weak, this push is the SOLE
/// thing keeping the target alive — remove it and the target dangles.
#[test]
fn attach_stores_strong_retain_in_registry() {
    let code = strip_comment_lines(&src_file(HELPER_RS));
    assert!(
        code.contains("TARGET_REGISTRY.with(") && code.contains("push(target)"),
        "CONTRACT (A5-22): attach_target_action_to_nsmenuitem must push the \
         strong `Retained<OpenAppMenuActionTarget>` into TARGET_REGISTRY — under \
         a WEAK `setTarget:` this registry retain is the ONLY keep-alive; without \
         it the target deallocates when the local handle drops and the menu click \
         messages a freed object. Not found in comment-stripped src/{HELPER_RS}."
    );
}

/// The doc must NOT (re-)claim that `setTarget:` retains the target — that is
/// the A5-22 inversion. Checked against the RAW source (prose included).
#[test]
fn doc_does_not_claim_settarget_retains() {
    let raw = src_file(HELPER_RS);
    for forbidden in [
        "retains the target",
        "AppKit's retain",
        "AppKit drops its retain",
    ] {
        assert!(
            !raw.contains(forbidden),
            "A5-22 doc inversion: src/{HELPER_RS} still contains {forbidden:?}. \
             `NSMenuItem::setTarget:` is WEAK (non-retaining); the keep-alive is \
             the TARGET_REGISTRY strong retain, not AppKit."
        );
    }
}

/// The doc must state the TRUE mechanism: the property is weak / non-retaining
/// and the registry is the keep-alive.
#[test]
fn doc_states_weak_target_and_registry_keepalive() {
    let raw = src_file(HELPER_RS);
    assert!(
        raw.contains("non-retaining") || raw.contains("weak"),
        "A5-22: src/{HELPER_RS} must document that `NSMenuItem::setTarget:` holds \
         the target WEAKLY (non-retaining) — the fact that inverts the old \
         'retains' claim."
    );
    // The old framing of the registry as a paranoid extra must be gone.
    assert!(
        !raw.contains("belt-and-braces") && !raw.contains("paranoid extra"),
        "A5-22: the TARGET_REGISTRY is the SOLE keep-alive under a weak \
         `setTarget:`, not a 'belt-and-braces' / 'paranoid extra' anchor — the \
         doc must not frame it as optional."
    );
}
