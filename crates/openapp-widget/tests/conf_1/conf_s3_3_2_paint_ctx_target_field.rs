//! §3.2 CONFORMANCE — `PaintCtx::target: PaintTarget` field.
//!
//! AP#15 HARD-RED source-presence guard (NOT trybuild — the prior `ui/`
//! compile-PASS driver was deleted; re-authored to the canonical
//! source-presence form per the `spec_red_arch-s3-interaction-primitives.rs`
//! precedent).
//!
//! - Doc feature: `PaintCtx` carries a PUBLIC `target` field naming the
//!   paint destination: `pub target: PaintTarget` (ARCHITECTURE.md §3.2,
//!   `docs/ARCHITECTURE.md:480`, "v0.2 addition for printing"). A widget's
//!   single `paint()` impl reads `ctx.target` to suppress focus rings /
//!   hover overlays / animations when painting to a `Print` surface
//!   (§3.2:484–494).
//! - ARCH ref: §3.2:480 (field) + §3.2:484–494 (PaintTarget enum + intent).
//! - Code gap: `crates/openapp-widget/src/paint.rs` defines NO `target`
//!   field on `PaintCtx`, and the `PaintTarget` enum itself does not exist
//!   (see the companion `conf_s3_3_2_paint_target_enum.rs`).
//! - Greens when: `PaintCtx` gains `pub target: PaintTarget` (and the
//!   `PaintTarget` enum lands), letting a paint body branch on the
//!   destination.
//!
//! This is a SOURCE-PRESENCE test: it references no crate symbols (so it
//! always COMPILES), reads the owning crate source via `std::fs`, strips
//! line-comments so a doc-comment mention cannot false-green it, normalizes
//! whitespace, and asserts the EXACT doc-spec'd field declaration is present.
//! It FAILS today (no `target` field) and GREENS only when the documented
//! `pub target: PaintTarget` field lands.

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

// SPEC-RED: PaintCtx must carry `pub target: PaintTarget` — ARCH §3.2:480
//
// Today `paint.rs` defines `painter` / `theme` / `scale_factor` /
// `damage_rect` / `widget_id` / `arena` (+ doc-hidden optionals) on PaintCtx,
// but NO `target` field. The guard normalizes whitespace and strips
// line-comments, then asserts the exact documented field declaration is
// present in code. It FAILS today (field absent) and GREENS when the
// documented `pub target: PaintTarget` field lands.
#[test]
fn paint_ctx_carries_target_field() {
    let src = read_crate_source("src/paint.rs");
    let code = strip_line_comments(&src);
    assert!(
        code.contains("struct PaintCtx"),
        "precondition: PaintCtx struct should exist in src/paint.rs (ARCH §3.2:475)"
    );
    let norm = normalize_ws(&code);
    assert!(
        norm.contains("pub target: PaintTarget"),
        "ARCH §3.2:480: PaintCtx must declare a public `pub target: \
         PaintTarget` field naming the paint destination, but src/paint.rs \
         defines no `target` field (and the `PaintTarget` enum is absent — \
         see conf_s3_3_2_paint_target_enum.rs)"
    );
}
