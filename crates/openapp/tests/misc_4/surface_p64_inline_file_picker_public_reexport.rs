//! InlineFilePicker reaches the widgets crate, umbrella root and umbrella prelude.
//! The source arms distinguish each export site; the runtime arm constructs
//! through the prelude using the root-exported type and reads the real signal.
//! w3-17 removes the undeclared compile-reachability feature and its warning
//! suppression: the shipped API is checked in every normal test selection.

#![forbid(unsafe_code)]

use std::path::PathBuf;

/// The two inline-file-picker public-surface symbols this entry introduces.
/// Each must be re-exported at the umbrella crate root (so
/// `openapp::InlineFilePicker` resolves) AND folded into the `pub mod prelude`
/// block (so `use openapp::prelude::*;` reaches it) — Doctrine rule 9
/// ("reachability is BOTH crates").
const PICKER_SYMBOLS: &[&str] = &[
    "inline_file_picker", // free-fn builder: `inline_file_picker(root) -> InlineFilePicker`
    "InlineFilePicker",   // the embedded file-browser widget (built on `Tree<FileNode>`)
];

/// Absolute path to a workspace `crates/<crate>/src/lib.rs`, resolved from this
/// test crate's manifest dir (`crates/openapp`).
fn crate_src_lib(crate_dir: &str) -> PathBuf {
    // CARGO_MANIFEST_DIR for this test = `<workspace>/crates/openapp`.
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace = manifest
        .parent() // crates/
        .and_then(|p| p.parent()) // workspace root
        .expect("openapp manifest dir has a crates/ parent and a workspace root");
    workspace.join("crates").join(crate_dir).join("src/lib.rs")
}

/// Strip Rust comments so a symbol mentioned only in a `//` comment or a
/// `/* … */` block (e.g. a "pre-check grep returned no occurrences" note, or a
/// doc-comment naming a future symbol) can NOT false-green the presence
/// assertions. Handles line comments, block comments, and skips string literals
/// so a `"//"` inside a string is not mistaken for a comment start.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Extract the body of the `pub mod prelude { … }` block by matched-brace span:
/// find the `pub mod prelude {` opener, then walk braces to its close. Returns
/// `(prelude_body, file_without_prelude_body)` so the two presence assertions
/// read MUTUALLY EXCLUSIVE source regions — a crate-root-only add lands OUTSIDE
/// the prelude body, and a prelude-only add lands OUTSIDE the "rest of file".
/// This is the false-green foreclosure (Doctrine: extract the prelude body so a
/// top-level-only add can't false-green).
fn split_prelude_block(src: &str) -> (String, String) {
    let opener = "pub mod prelude {";
    let open_idx = src
        .find(opener)
        .expect("crates/openapp/src/lib.rs must contain a `pub mod prelude {` block");
    // The brace that opens the block is the last char of `opener`.
    let brace_open = open_idx + opener.len() - 1;
    let bytes = src.as_bytes();
    let mut depth = 0usize;
    let mut close_idx = None;
    let mut i = brace_open;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    close_idx = Some(i);
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let close_idx =
        close_idx.expect("`pub mod prelude {` block must have a matching closing brace");
    // Body = between the opening and closing brace (exclusive).
    let body = src[brace_open + 1..close_idx].to_string();
    // Rest = everything OUTSIDE the prelude body (before the opener + after the
    // close). A crate-root re-export lives here, never in `body`.
    let mut rest = String::with_capacity(src.len());
    rest.push_str(&src[..brace_open + 1]);
    rest.push_str(&src[close_idx..]);
    (body, rest)
}

/// `true` iff `haystack` contains `needle` as a WHOLE word (so `InlineFilePicker`
/// does not match inside `InlineFilePickerBuilder`, and `inline_file_picker`
/// does not match inside `inline_file_picker_internal`). Word chars =
/// `[A-Za-z0-9_]`.
fn contains_word(haystack: &str, needle: &str) -> bool {
    let nb = needle.as_bytes();
    let hb = haystack.as_bytes();
    if nb.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let pos = start + rel;
        let before_ok = pos == 0 || !is_word_byte(hb[pos - 1]);
        let after = pos + nb.len();
        let after_ok = after >= hb.len() || !is_word_byte(hb[after]);
        if before_ok && after_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

// ───────────────────────────────────────────────────────────────────────
// SITE (1) — crate-root re-export: `openapp::InlineFilePicker` resolves.
//
// Reads `crates/openapp/src/lib.rs` with the `pub mod prelude { … }` body
// REMOVED, comment-stripped, so a prelude-only add cannot satisfy this and a
// comment mention cannot false-green it. Each picker symbol must appear in a
// crate-root `pub use openapp_widgets::{ … }` (or `pub use openapp_widgets::X`)
// re-export.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn crate_root_reexports_inline_file_picker_surface() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let (_prelude_body, outside_prelude) = split_prelude_block(&src);
    let code = strip_comments(&outside_prelude);

    // The crate-root re-export must flow from `openapp_widgets` (the widgets
    // crate is where the inline-file-picker card defines the surface).
    assert!(
        code.contains("openapp_widgets"),
        "sanity: lib.rs (outside the prelude block) must re-export from \
         openapp_widgets"
    );

    for sym in PICKER_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (inline-file-picker, site 1/crate-root): `crates/openapp/src/lib.rs` \
             must re-export `{sym}` at the umbrella crate root (a top-level \
             `pub use openapp_widgets::{{ … {sym} … }}` line near lib.rs:744, \
             OUTSIDE the `pub mod prelude` block) so `openapp::{sym}` resolves \
             in app code. It is absent today — this is the inline-file-picker \
             crate-root public-surface gap. Greens when the inline-file-picker-core \
             card adds the crate-root re-export; AP#18: removing it re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (2) — prelude block: `use openapp::prelude::*;` reaches the surface.
//
// EXTRACTS the `pub mod prelude { … }` block body (matched-brace span) and
// asserts the picker symbols are present INSIDE it, comment-stripped. A
// crate-root-only add lands the symbols OUTSIDE this body → stays RED. This is
// the false-green foreclosure (Doctrine: extract the prelude block body so a
// top-level-only add can't false-green).
// ───────────────────────────────────────────────────────────────────────
#[test]
fn prelude_block_reexports_inline_file_picker_surface() {
    let lib = crate_src_lib("openapp");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let (prelude_body, _outside) = split_prelude_block(&src);
    let code = strip_comments(&prelude_body);

    // The prelude block re-exports through `crate::{ … }` (it lives in the
    // umbrella crate, so it pulls from `crate`, not `openapp_widgets`). Sanity
    // that we extracted a real prelude body and not an empty span.
    assert!(
        code.contains("pub use crate::"),
        "sanity: the extracted `pub mod prelude` body must contain its \
         `pub use crate::{{ … }}` re-exports (extraction span is wrong if not)"
    );

    for sym in PICKER_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (inline-file-picker, site 2/prelude): the `pub mod prelude {{ … }}` \
             block in `crates/openapp/src/lib.rs` (~:1390) must fold in `{sym}` \
             (a `pub use crate::{{ … {sym} … }}` line INSIDE the prelude block) so \
             `use openapp::prelude::*;` reaches it unqualified. It is absent from \
             the extracted prelude body today — a crate-root-only re-export does \
             NOT satisfy this (the symbol must be INSIDE the prelude span). This \
             is the inline-file-picker prelude public-surface gap. Greens when the \
             inline-file-picker-core card folds it into the prelude; AP#18: \
             removing the prelude entry re-REDs this."
        );
    }
}

// ───────────────────────────────────────────────────────────────────────
// SITE (3) — widgets crate root: the umbrella has a surface to re-export.
//
// `crates/openapp-widgets/src/lib.rs` (near :444) must re-export the picker
// surface from its (NEW) `inline_file_picker` module. Without this, sites (1)
// and (2) have nothing to pull.
// ───────────────────────────────────────────────────────────────────────
#[test]
fn widgets_crate_root_reexports_inline_file_picker_surface() {
    let lib = crate_src_lib("openapp-widgets");
    let src =
        std::fs::read_to_string(&lib).unwrap_or_else(|e| panic!("read {}: {e}", lib.display()));
    let code = strip_comments(&src);

    for sym in PICKER_SYMBOLS {
        assert!(
            contains_word(&code, sym),
            "GAP (inline-file-picker, site 3/widgets-root): \
             `crates/openapp-widgets/src/lib.rs` must re-export `{sym}` from its \
             (NEW) `inline_file_picker` module (e.g. `pub use inline_file_picker::\
             {{ … {sym} … }};` after `pub mod inline_file_picker;`) so the umbrella \
             can re-export it in turn. It is absent today — the \
             `inline_file_picker` module does not exist. This is the \
             inline-file-picker widgets-crate public-surface gap. Greens when the \
             inline-file-picker-core card lands `crates/openapp-widgets/src/\
             inline_file_picker.rs` + its re-export; AP#18: removing it re-REDs \
             this."
        );
    }
}

// The shipped constructor and signal are exercised, not only type-checked.
#[test]
fn names_resolve_and_read_selected() {
    let rt = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
    rt.scope_run(|| {
        use openapp::prelude::*;
        let construct: fn(PathBuf) -> openapp::InlineFilePicker = inline_file_picker;
        let picker = construct(std::env::temp_dir());
        let selected: openapp::ReadSignal<PathBuf> = picker.selection_signal().clone();
        assert_eq!(selected.get(), PathBuf::new());
    });
}
