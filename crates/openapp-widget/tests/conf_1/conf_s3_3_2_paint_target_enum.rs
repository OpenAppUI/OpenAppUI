//! §3.2 CONFORMANCE — the `PaintTarget` enum.
//!
//! AP#15 HARD-RED source-presence guard (NOT trybuild — the prior `ui/`
//! compile-PASS driver was deleted; re-authored to the canonical
//! source-presence form per the `spec_red_arch-s3-interaction-primitives.rs`
//! precedent).
//!
//! - Doc feature: a public `PaintTarget` enum naming the paint destination
//!   (ARCHITECTURE.md §3.2, `docs/ARCHITECTURE.md:484–494`):
//!
//!   ```text
//!   #[derive(Clone, Copy, Debug, PartialEq, Eq)]
//!   #[non_exhaustive]
//!   pub enum PaintTarget {
//!       Screen,  // On-screen window. Default.
//!       Print,   // Print or PDF surface.
//!   }
//!   ```
//!
//!   It "lets a single `paint()` impl produce screen output and
//!   printer-friendly output via the same code path."
//! - ARCH ref: §3.2:488 (`pub enum PaintTarget`) + §3.2:484–494 (full shape).
//! - Code gap: `PaintTarget` does not exist anywhere in `openapp-widget`
//!   (no `pub enum PaintTarget` definition, no `pub use` re-export from
//!   `lib.rs`). The ONLY mention is a doc-comment in `lib.rs:38`
//!   (`//! - PaintTarget::{Screen, Print}`) — which is why this guard strips
//!   line-comments before scanning, so that doc mention cannot false-green
//!   it. It is the companion of the missing `PaintCtx::target` field
//!   (`conf_s3_3_2_paint_ctx_target_field.rs`).
//! - Greens when: the `PaintTarget` enum (with `Screen` + `Print` variants)
//!   is added to `openapp-widget` and re-exported from the crate root.
//!
//! This is a SOURCE-PRESENCE test: it references no crate symbols (so it
//! always COMPILES), reads the owning crate sources via `std::fs`, strips
//! line-comments (so the `lib.rs:38` doc mention cannot false-green it),
//! normalizes whitespace, and asserts the enum definition + both documented
//! variants are present in real code. It FAILS today (no enum definition,
//! only a doc-comment) and GREENS only when the enum lands.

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
/// false-green the scan. This is LOAD-BEARING here: `lib.rs:38` contains the
/// doc-comment `//! - PaintTarget::{Screen, Print}`, which a naive
/// `contains("PaintTarget")` scan would mistake for the real enum.
fn strip_line_comments(s: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(s)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

// SPEC-RED: a `pub enum PaintTarget { Screen, Print }` must exist — ARCH §3.2:484–494
//
// Today the ONLY occurrence of `PaintTarget` in openapp-widget is the
// `lib.rs:38` doc-comment `//! - PaintTarget::{Screen, Print}`; there is NO
// real enum definition. The guard scans paint.rs + lib.rs AFTER stripping
// line-comments (so that doc mention is removed), normalizes whitespace, and
// asserts the enum definition plus both documented variants are present in
// real code. It FAILS today (no `enum PaintTarget` in stripped source) and
// GREENS when the enum lands with `Screen` + `Print` variants.
#[test]
fn paint_target_enum_exists_with_screen_and_print() {
    // The enum may land in either paint.rs (next to PaintCtx) or be defined
    // at the crate root; scan both owning sources, comment-stripped.
    let paint = strip_line_comments(&read_crate_source("src/paint.rs"));
    let lib = strip_line_comments(&read_crate_source("src/lib.rs"));
    let combined = format!("{paint}\n{lib}");
    let norm = normalize_ws(&combined);

    // Precondition: prove the comment-strip removes a doc-comment mention, so
    // a green can only come from a REAL definition, never a doc comment.
    let doc_only = normalize_ws(&strip_line_comments(
        "//! - PaintTarget::{Screen, Print}\n/// pub enum PaintTarget { Screen, Print }\n",
    ));
    assert!(
        !doc_only.contains("PaintTarget"),
        "precondition: the comment-strip must remove a doc-comment mention so \
         it cannot false-green this guard (left: {doc_only:?})"
    );

    assert!(
        norm.contains("enum PaintTarget"),
        "ARCH §3.2:488: a `pub enum PaintTarget` must be defined in \
         openapp-widget (paint.rs or the crate root), but no `enum \
         PaintTarget` definition exists — only the `lib.rs:38` doc-comment \
         mention (which this guard strips)"
    );
    assert!(
        norm.contains("pub enum PaintTarget"),
        "ARCH §3.2:488: the `PaintTarget` enum must be `pub enum PaintTarget` \
         (public, per the documented shape), but no public enum definition is \
         present in real code"
    );
    assert!(
        norm.contains("Screen"),
        "ARCH §3.2:490: `PaintTarget` must declare the `Screen` variant"
    );
    assert!(
        norm.contains("Print"),
        "ARCH §3.2:492: `PaintTarget` must declare the `Print` variant"
    );
}
