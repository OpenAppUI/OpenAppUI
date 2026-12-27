//! INTENTIONAL RED — Phase 6 (Rich Text + Spell-Check) source-presence witness.
//!
//! EXPECTED TO FAIL until phase6 p6 HTML-paste normalizer card (DECISIONS.md §5
//! card 6: "HTML-paste normalizer (`openapp-text`, D2a/D10)").
//!
//! ## Gap
//! `openapp-text` does NOT yet expose an HTML→styled-runs normalizer. The crate
//! source (`crates/openapp-text/src/*.rs`) mentions the rich-text design only in
//! DOC COMMENTS (`style.rs:19`, `layout.rs:471`, `model.rs:37` reference Phase 6 /
//! `StyledTextModel` in prose) — there is NO `pub fn normalize_html(fragment: &str)`
//! anywhere in the crate's executable source. The Office-cruft → default-styled-runs
//! normalizer specified by ARCHITECTURE.md §11.4 (~:5109) + §9.10 (~:4334) is absent.
//!
//! ## Why this is RED *now* (and for the RIGHT reason)
//! This is a GREENFIELD primitive: the symbol is genuinely ABSENT, so a behavioral
//! RED (one that calls `normalize_html(...)` and asserts on its styled-run output)
//! cannot even COMPILE. Per the house AP#15 SOURCE-PRESENCE idiom (precedent:
//! `crates/openapp-widget/tests/spec_2/spec_red_arch-s3-interaction-primitives.rs`,
//! `crates/openapp-text/tests/spec_red_arch-s9-text-model-caret-ime.rs`) this witness
//! references NO crate symbols — only `std::fs` + `env!("CARGO_MANIFEST_DIR")` — so it
//! ALWAYS compiles, reads the crate's `src/` at runtime, STRIPS comments first (so a
//! doc-comment mention does not false-GREEN), and asserts the spec'd public fn
//! signature is present in real (comment-stripped) source. It fails today at the
//! genuine presence assertion because the symbol does not exist — NOT a compile error,
//! NOT a missing-file panic (the `src/` walk is defensive: an absent home module simply
//! means the symbol is not found, which is the assertion failing, not an unwrap).
//!
//! ## What it pins (DECISIONS.md D2a / D10 — the brief WINS over stale ARCH prose)
//! D2a relocates the normalizer OUT of `openapp-platform` (which stays pure transport,
//! `Clipboard::get_html() -> Option<String>`) and INTO `openapp-text` as a string-in /
//! styled-runs-out function — the only acyclic home (a `StyledTextModel`-producing
//! normalizer in `openapp-platform` would force the compile-blocking cycle
//! `platform → text → widget → platform`). The portable Office-cruft normalization
//! (mso-* CSS, `<o:p>`, conditional comments, `<!--StartFragment-->` markers, malformed
//! UTF-8) is in-scope NOW (Word-for-Mac yields the same cruft via `NSPasteboardTypeHTML`).
//! Spec'd entry point: `pub fn normalize_html(fragment: &str) -> <default styled runs>`.
//! The witness asserts the fn is PUBLIC, takes a `&str` fragment, and RETURNS something
//! (the default styled representation — `StyledString` / styled runs per D2b); it does
//! NOT over-pin the exact return type, which the card finalizes.
//!
//! ## AP#18 revert-replay
//! Once the card lands `pub fn normalize_html(fragment: &str) -> …` in `openapp-text`,
//! this witness GREENS. Deleting / renaming the landed symbol (the AP#18 revert) must
//! re-RED it — the assertion reads live source, so the dependence is real, not a proxy.
//!
//! ## DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertion.
//! A release `cargo test` on `main` is intentionally not-100%-green while this RED is
//! open — BY DESIGN (the repo maintains a known-RED spec backlog). This witness flips
//! GREEN only when the real production wiring lands, never by editing the test.
//!
//! ## Registry
//! `docs/build/phase6-RichText/INDEX.md`
//! (absolute: $WORKTREE/docs/build/phase6-RichText/INDEX.md)

use std::fs;

/// Strip `//` line comments and `/* */` block comments from Rust source BEFORE
/// matching, so a DOC-COMMENT mention of `normalize_html` (which exists in
/// `style.rs` / `layout.rs` / `model.rs` prose) cannot false-GREEN the
/// presence assertion. A simple scanner is sufficient here: it does not need to
/// be string-literal-aware because the spec'd signature we match contains no
/// `//` or `/*` sequences, and the only risk we are guarding against is a
/// commented-out / documented mention being counted as a real declaration.
fn strip_comments(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`openapp_test_source::walk`).
    openapp_test_source::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

/// Collapse all ASCII whitespace runs to a single space so signature matching is
/// robust to formatting / line-wrapping in the source.
fn normalize_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Read EVERY `*.rs` file directly under `crates/openapp-text/src/`, strip its
/// comments, and concatenate the comment-free, whitespace-normalized bodies.
///
/// DEFENSIVE BY DESIGN: the normalizer's eventual home module
/// (e.g. `src/clipboard_html.rs` or a `src/normalize_html.rs`) does NOT exist
/// yet. We therefore walk whatever `*.rs` files ARE present rather than reading
/// one hard-coded path — an absent home module is simply "the symbol is not
/// found in any file" (the presence assertion fails), NOT a `read_to_string`
/// unwrap panic dressed up as the assertion. The `src/` directory itself MUST
/// exist (the crate ships today); if it ever does not, that is a genuine setup
/// breakage and we surface it explicitly.
fn read_crate_src_comment_stripped() -> String {
    let src_dir = format!("{}/src", env!("CARGO_MANIFEST_DIR"));
    let entries = fs::read_dir(&src_dir).unwrap_or_else(|e| {
        panic!(
            "setup: openapp-text src dir `{src_dir}` must be readable (the crate \
             ships today): {e}"
        )
    });

    let mut combined = String::new();
    for entry in entries {
        let entry = entry.expect("setup: readable dir entry under openapp-text/src");
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            // read_to_string can fail only on a genuine IO error for a file the
            // dir walk just reported — surface that as setup breakage, not a
            // silent skip that could mask the real source.
            let body = fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!("setup: failed to read openapp-text source {path:?}: {e}")
            });
            combined.push_str(&strip_comments(&body));
            combined.push('\n');
        }
    }
    normalize_ws(&combined)
}

// SPEC-RED (Phase 6, card 6 — HTML-paste normalizer): `openapp-text` must expose
// a PUBLIC HTML→styled-runs normalizer `pub fn normalize_html(fragment: &str) -> …`
// (DECISIONS.md D2a; ARCHITECTURE.md §11.4 ~:5109 normalizer + §9.10 ~:4334 styled
// runs). Fails today because the symbol is genuinely ABSENT from the crate's
// (comment-stripped) source — only doc-comment prose mentions Phase 6 rich text.
// Greens when the card lands the function; re-REDs if it is later deleted/renamed.
#[test]
fn openapp_text_exposes_public_normalize_html_taking_str_fragment() {
    let src = read_crate_src_comment_stripped();

    // (a) A PUBLIC `normalize_html` fn must exist (not a private helper, not a
    //     doc-comment mention — comments are already stripped above).
    assert!(
        src.contains("pub fn normalize_html"),
        "Phase 6 / DECISIONS.md D2a requires `openapp-text` to expose a PUBLIC \
         HTML→styled-runs normalizer `pub fn normalize_html(fragment: &str) -> …`, \
         but no `pub fn normalize_html` declaration is present anywhere in the \
         crate's (comment-stripped) source. (D2a: the normalizer lives in \
         openapp-text — NOT openapp-platform, which stays pure transport — so the \
         dependency graph stays acyclic.)"
    );

    // (b) It must take a `&str` fragment (the clean, Windows-CF_HTML-envelope-free
    //     entry point per D10 — string-in / styled-runs-out). We assert the
    //     parameter shape without over-pinning the exact parameter name, but DO
    //     require the `(fragment: &str` shape the brief specifies.
    assert!(
        src.contains("pub fn normalize_html(fragment: &str)"),
        "Phase 6 / DECISIONS.md D2a/D10 require the normalizer entry point \
         `pub fn normalize_html(fragment: &str) -> <default styled runs>` \
         (string-in / styled-runs-out, so Windows CF_HTML drops in later with zero \
         normalizer changes), but the `(fragment: &str)` parameter shape is not \
         present on a `pub fn normalize_html`."
    );

    // (c) It must RETURN something (the default styled representation — styled runs
    //     / `StyledString` per D2b). We deliberately do NOT pin the exact return
    //     type (the card finalizes it); we only require the fn is fallible-or-total
    //     value-returning, i.e. it has a `-> …` arrow after the `&str` fragment.
    let signature_with_return = "pub fn normalize_html(fragment: &str) ->";
    assert!(
        src.contains(signature_with_return),
        "Phase 6 / DECISIONS.md D2b require `normalize_html` to YIELD the default \
         styled representation (styled runs / `StyledString`), i.e. \
         `pub fn normalize_html(fragment: &str) -> <styled runs>`, but the function \
         (if present) returns nothing — no `-> …` after the `&str` fragment. \
         (The exact return type is intentionally NOT pinned here so the card may \
         finalize it; only the &str-in / styled-out shape is enforced.)"
    );
}
